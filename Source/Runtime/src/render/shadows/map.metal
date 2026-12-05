#include <metal_stdlib>
using namespace metal;
struct Lit { float4 position [[position]]; ushort owner [[flat]]; };
vertex Lit shadow_vertex(uint id [[vertex_id]], const device float4 *p [[buffer(0)]], constant float4x4 &light [[buffer(1)]]) {
    Lit o;
    float4 c = light * float4(p[id].xyz, 1.0);
    o.position = float4(c.xy, c.z * c.w, c.w);  // z linear after the divide
    o.owner = ushort(p[id].w);
    return o;
}
// Whose shadow: the caster's number of the face nearest the light (`Gpu::owner`).
fragment ushort shadow_fragment(Lit in [[stage_in]]) { return in.owner; }

// The closed map's minimum depths as a pyramid (`Gpu::close`), for the shadow pass's early out:
// level 0 holds the minimum of each 2 x 2 texels, each level above that of 2 x 2 of the one
// below.
kernel void min_first(depth2d<float> from [[texture(0)]], texture2d<float, access::write> to [[texture(1)]],
                      uint2 at [[thread_position_in_grid]]) {
    if (at.x >= to.get_width() || at.y >= to.get_height()) return;
    uint2 b = at * 2;
    float m = min(min(from.read(b), from.read(b + uint2(1, 0))), min(from.read(b + uint2(0, 1)), from.read(b + uint2(1, 1))));
    to.write(float4(m), at);
}
kernel void min_next(texture2d<float, access::read> from [[texture(0)]], texture2d<float, access::write> to [[texture(1)]],
                     uint2 at [[thread_position_in_grid]]) {
    if (at.x >= to.get_width() || at.y >= to.get_height()) return;
    uint2 b = at * 2;
    float m = min(min(from.read(b).r, from.read(b + uint2(1, 0)).r), min(from.read(b + uint2(0, 1)).r, from.read(b + uint2(1, 1)).r));
    to.write(float4(m), at);
}

// The scenery's depths without their terraces (`Gpu::smooth`): the locations' depth pictures
// have only about 8 bits of precision (in the user's quick-save battle a column reads 40465 x3,
// 40245 x3, 40025 x4, ...: steps of 220 of 65535, each 3-4 game pixels tall), so the ground
// rebuilt from them is a staircase and a shadow's edge jumps from step to step. Each depth becomes
// the mean of those within REACH pixels across (`s.z` 1), then down (0), that lie within two steps
// of it (so walls and kerbs keep their edges). 1.0 (nothing) stays. (On the CPU it costs 2.9 ms a
// frame on one core, 0.9 on all: `--profile-shadows`.)
kernel void smooth_depths(const device float *from [[buffer(0)]], device float *to [[buffer(1)]],
                          constant uint3 &s [[buffer(2)]], uint2 at [[thread_position_in_grid]]) {
    const int REACH = 4;  // SMOOTH_REACH in map.rs
    const float NEAR = 2.0 * 220.0 / 65535.0;
    if (at.x >= s.x || at.y >= s.y) return;
    uint i = at.y * s.x + at.x;
    float v = from[i];
    if (v >= 1.0) { to[i] = v; return; }
    float sum = 0.0, n = 0.0;
    for (int k = -REACH; k <= REACH; k++) {
        int x = int(at.x) + (s.z != 0 ? k : 0), y = int(at.y) + (s.z != 0 ? 0 : k);
        if (x < 0 || y < 0 || x >= int(s.x) || y >= int(s.y)) continue;
        float u = from[uint(y) * s.x + uint(x)];
        if (abs(u - v) <= NEAR) { sum += u; n += 1.0; }
    }
    to[i] = precise::divide(sum, n);
}

// The map closed (`Gpu::close`): the nearest depth around each texel, then the farthest around
// that, CLOSE texels each way: cracks up to 2 x CLOSE texels wide filled, outlines kept. Each
// over a square as one pass along the rows, then one down the columns (`step`): the same result
// with 2 x 5 reads instead of 25.
constant int CLOSE = 2;
struct Whole { float4 position [[position]]; };
vertex Whole close_vertex(uint id [[vertex_id]]) {
    Whole o;
    o.position = float4(float(id == 1) * 4.0 - 1.0, float(id == 2) * 4.0 - 1.0, 0.0, 1.0);
    return o;
}
struct Closed { float depth [[depth(any)]]; };
fragment Closed close_nearest(Whole in [[stage_in]], depth2d<float> from [[texture(0)]], constant int2 &step [[buffer(0)]]) {
    int2 c = int2(in.position.xy), last = int2(from.get_width() - 1, from.get_height() - 1);
    float m = 1.0;
    for (int k = -CLOSE; k <= CLOSE; k++)
        m = min(m, from.read(uint2(clamp(c + k * step, int2(0), last))));
    Closed o;
    o.depth = m;
    return o;
}
fragment Closed close_farthest(Whole in [[stage_in]], depth2d<float> from [[texture(0)]], constant int2 &step [[buffer(0)]]) {
    int2 c = int2(in.position.xy), last = int2(from.get_width() - 1, from.get_height() - 1);
    float m = 0.0;
    for (int k = -CLOSE; k <= CLOSE; k++)
        m = max(m, from.read(uint2(clamp(c + k * step, int2(0), last))));
    Closed o;
    o.depth = m;
    return o;
}

// The characters' lighting seen from the camera (`draw_facing`): n · L of the smooth vertex
// normals, interpolated across each face, and the camera depth, at LIT_SCALE x game pixels.
struct FacingParams { float w; float h; float k; uint perspective; };
struct Facing { float4 position [[position]]; float facing; float depth; };
vertex Facing facing_vertex(uint id [[vertex_id]], const device float4 *v [[buffer(0)]], constant FacingParams &s [[buffer(1)]]) {
    float3 p = v[id].xyz;
    // The inverse of the shadow pass's screen_to_camera (a screen coordinate is 0.998 x the camera's).
    float2 n = s.perspective != 0 ? p.xy * (s.k * 0.998) / p.z : p.xy * 0.998;
    Facing o;
    // Game pixel g (Direct3D's centres at g - 0.5) at clip 2 g / size - 1.
    o.position = float4(n.x + 1.0 / s.w, n.y - 1.0 / s.h, clamp(-p.z * 0.998, 0.0, 1.0), 1.0);
    o.facing = v[id].w;
    o.depth = -p.z;
    return o;
}
fragment float2 facing_fragment(Facing in [[stage_in]]) { return float2(in.facing, in.depth); }
