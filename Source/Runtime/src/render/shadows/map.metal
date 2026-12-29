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

// The scenery's depths with open stairs as the ramp that is walked on them (render/shadows/ramps.rs): through the
// holes between their steps lies the floor far below. A pixel of the ramp is marked by `ON_STAIRS` added.
// The CPU's twin: `ramps::laid`.
// Each of the stairs (`ramps::Laid`): from, way; sides, ends; plane, how far before it something else stands.
constant float ON_STAIRS = 2.0;
struct LaidView { float2 camera, centre; float pull; uint width, count; float unused; };
kernel void lay_stairs(const device float *raw [[buffer(0)]], device float *to [[buffer(1)]], constant LaidView &v [[buffer(2)]],
                       const device float4 *stairs [[buffer(3)]], uint2 at [[thread_position_in_grid]]) {
    if (at.x >= v.width) return;
    uint i = at.y * v.width + at.x;
    float z = raw[i];
    float2 g = float2(at) + 0.5, p = v.camera + g + (g - v.centre) * v.pull;
    for (uint k = 0; k < v.count; k++) {
        float4 link = stairs[3 * k], ends = stairs[3 * k + 1], plane = stairs[3 * k + 2];
        float2 off = p - link.xy;
        float across = off.x * link.w - off.y * link.z, on = dot(plane.xy, p) + plane.z;
        if (across >= ends.x && across <= ends.y && on > ends.z && on < ends.w && z > on - plane.w) {
            z = on + ON_STAIRS;
            break;
        }
    }
    to[i] = z;
}

// The scenery's depths without their terraces (`Gpu::smooth`): the locations' depth pictures
// have about 8 bits, so the ground rebuilt from them is a staircase and a shadow's edge jumps from
// step to step: in broad steps where the ground is far off (20 game pixels tall in the port chief's
// room), and by up to two steps a row where a low camera looks along it (the small rooms). So
// not the mean of the depths around but the line through them (weighted least squares), across, then
// down: it takes the steps out at any slope, and its slope carries the depth between the pixels
// (`smooth_scenery`). A line runs up to REACH pixels each way, as far as the depths go on without a
// jump (a step from pixel to pixel unlike both the one before and the one after); where it
// misses the pixel's own depth by more than the steps can explain (a crease, as a wall's foot), a
// shorter one. Each pixel becomes (depth, slope across, slope down, 1 on open stairs). 1.0 (nothing) stays.
// The CPU's twin for one point: `smoothed_depth` in map.rs.
constant int REACH = 12;             // SMOOTH_REACH in map.rs
constant float STEP = 256.0 / 65535.0;  // DEPTH_STEP in map.rs
kernel void smooth_depths(const device float *raw [[buffer(0)]], device float4 *to [[buffer(1)]],
                          constant uint3 &s [[buffer(2)]], const device float4 *across [[buffer(3)]],
                          uint2 at [[thread_position_in_grid]]) {
    if (at.x >= s.x || at.y >= s.y) return;
    uint i = at.y * s.x + at.x;
    bool first = s.z != 0;
    // The depths in a row, NAN past the picture's edge and where there is nothing.
    float z[2 * REACH + 3], other[2 * REACH + 3];
    const int M = REACH + 1;
    for (int k = -M; k <= M; k++) {
        int x = int(at.x) + (first ? k : 0), y = int(at.y) + (first ? 0 : k);
        bool in = x >= 0 && y >= 0 && x < int(s.x) && y < int(s.y);
        uint j = in ? uint(y) * s.x + uint(x) : i;
        float4 v = first ? float4(raw[j] >= ON_STAIRS ? raw[j] - ON_STAIRS : raw[j], 0.0, 0.0, 0.0) : across[j];
        z[k + M] = in && v.x < 1.0 ? v.x : -1.0;
        other[k + M] = v.y;
    }
    float own = z[M];
    if (own < 0.0) { to[i] = float4(1.0, 0.0, 0.0, 0.0); return; }
    // How far the surface goes on each way.
    int2 far = 0;
    for (int side = 0; side < 2; side++) {
        int d = side == 0 ? -1 : 1;
        for (int k = 1; k <= REACH; k++) {
            float u = z[M + d * k], p = z[M + d * (k - 1)];
            if (u < 0.0) break;
            float step = u - p;
            float before = z[M + d * (k - 2)], after = z[M + d * (k + 1)];
            bool goes_on = abs(step) < 1.5 * STEP || (before >= 0.0 && abs(p - before - step) < 1.5 * STEP)
                || (after >= 0.0 && abs(after - u - step) < 1.5 * STEP);
            if (!goes_on) break;
            far[side] = k;
        }
    }
    float4 best = float4(own, first ? 0.0 : other[M], 0.0, 0.0);
    for (int reach = REACH; reach >= 3; reach /= 2) {
        float n = 0.0, sk = 0.0, skk = 0.0, su = 0.0, sku = 0.0, so = 0.0;
        for (int k = -min(far.x, reach); k <= min(far.y, reach); k++) {
            float t = float(k) / float(reach + 1), w = 1.0 - t * t, u = z[M + k] - own;
            n += w; sk += w * k; skk += w * k * k; su += w * u; sku += w * k * u; so += w * other[M + k];
        }
        float det = n * skk - sk * sk;
        if (det < 1e-3) break;
        float slope = (n * sku - sk * su) / det, off = (su - slope * sk) / n;
        if (abs(off) > 0.75 * STEP) continue;
        best = first ? float4(own + off, slope, 0.0, 0.0) : float4(own + off, so / n, slope, 0.0);
        break;
    }
    best.w = !first && raw[i] >= ON_STAIRS ? 1.0 : 0.0;
    to[i] = best;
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
