
// --- The floating dust (render/dust.rs, renderer/dust.rs; Runtime/Dust.md) ---
// `camera`, `centre` and `pull` as the view has them (zoom.rs), `cell` the map pixels a texel of
// `light` covers, `time` in seconds; `walkers`: the feet of who is in the room (map pixels) and how
// much each stirs the air, 0 to 1; `grids`: each layer's cells across and down, the number of its
// first speck and its cell's side (map pixels).
struct Dust { float2 camera; float2 centre; float2 map_size; float pull; float cell; float time; float strength; float count; float unused; float4 walkers[4]; float4 grids[3]; };

// The furthest the air is moved (`dust_moved`), map pixels.
#define DUST_REACH 40.0

// How far the air at map point `at` is moved: by the room's slow currents, and out of each
// walker's way and around it (a body is a column some 70 map pixels up from its feet).
static float2 dust_moved(float2 at, constant Dust &d) {
    float t = d.time;
    float2 moved = 7.0 * float2(sin(at.y * 0.021 + t * 0.13) + 0.6 * sin(at.x * 0.034 - t * 0.21),
                                cos(at.x * 0.017 - t * 0.11) + 0.6 * sin(at.y * 0.043 + t * 0.17));
    for (int i = 0; i < int(d.count); i++) {
        float4 w = d.walkers[i];
        float2 from = at - float2(w.x, clamp(at.y, w.y - 70.0, w.y));
        float far = length(from);
        float2 out = from / max(far, 1e-3);
        // Further on the side it turns to (each walker its own), so the air goes around.
        float side = (i & 1) != 0 ? -1.0 : 1.0;
        moved += w.z * exp(-far * far / (42.0 * 42.0)) * (14.0 * out * far / (far + 8.0) + 9.0 * side * float2(-out.y, out.x));
    }
    return moved;
}

static float3 dust_hash(float2 cell, float layer) {
    float3 p = fract(float3(cell.xyx) * float3(0.1031, 0.1030, 0.0973) + layer * 0.371);
    p += dot(p, p.yzx + 33.33);
    return fract((p.xxy + p.yzz) * p.zyx);
}

// A speck: a small square, one for each cell of each layer's grid that may be in view. Three
// layers, each a grid on the map with at most one speck a cell, which wanders inside its cell. The
// grids drift, each its own slow way, and the air's movement carries the specks along.
struct DustPoint {
    float4 position [[position]];
    float2 off;                 // from the speck's middle, in its size
    float2 at;                  // the map point
    float3 lit [[flat]];        // its light
};

vertex DustPoint vertex_dust(uint id [[vertex_id]], uint speck [[instance_id]], constant Dust &d [[buffer(0)]],
                             constant Fit &f [[buffer(1)]], texture2d<float> light [[texture(0)]]) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    const float2 corners[6] = { float2(-1, -1), float2(1, -1), float2(-1, 1), float2(1, -1), float2(1, 1), float2(-1, 1) };
    // The drift (map pixels a second), the brightness and the specks' least size (map pixels) of
    // each layer. The last is near the camera: few, large, soft and faint.
    const float sizes[3] = { 0.5, 0.65, 1.5 };
    const float2 drifts[3] = { float2(-1.3, 0.7), float2(0.9, 0.5), float2(-0.4, 1.1) };
    const float brights[3] = { 0.8, 1.0, 0.3 };
    // No speck: a square of no size.
    DustPoint o;
    o.position = float4(-3.0, -3.0, 0.0, 1.0);
    o.off = float2(0.0);
    o.at = float2(0.0);
    o.lit = float3(0.0);
    int i = speck >= uint(d.grids[2].z) ? 2 : (speck >= uint(d.grids[1].z) ? 1 : 0);
    float4 grid = d.grids[i];
    uint n = speck - uint(grid.z);
    float side = grid.w, t = d.time;
    // The cells from the view's corner on, with `DUST_REACH` around it for the air's movement.
    float2 corner = d.camera - d.centre * d.pull - DUST_REACH + drifts[i] * t;
    float2 cell = floor(corner / side) + float2(n % uint(grid.x), n / uint(grid.x));
    // A speck comes and goes, and comes back as another: elsewhere in the cell, or not at all.
    // `b` is the cell's own (its paces and the speck's size), `a` each speck's.
    float3 b = dust_hash(cell + 57.0, float(i) + 3.0);
    float age = t * 0.035 * (0.5 + b.y) + b.z * 7.0;
    float3 a = dust_hash(cell + 31.0 * fract(floor(age) * 0.137), float(i));
    if (a.z > 0.72) return o;
    float2 turn = 6.2832 * a.xy;
    float2 middle = 0.5 + 0.30 * float2(sin(t * (0.21 + 0.30 * b.x) + turn.x), cos(t * (0.17 + 0.30 * b.y) + turn.y))
                        + 0.08 * float2(sin(t * (0.9 + 0.8 * b.y) + turn.y), sin(t * (0.7 + 0.9 * b.x) + turn.x * 3.0));
    float2 still = (cell + middle) * side - drifts[i] * t;
    float2 at = still + dust_moved(still, d);
    if (any(at < 0.0) || any(at >= d.map_size)) return o;
    float3 lit = light.sample(near_edge, at / (d.cell * float2(light.get_width(), light.get_height())), level(0.0)).rgb;
    lit *= lit;
    // Mostly white: in a lamp's full colour the specks were taken for sparks.
    lit = mix(float3(dot(lit, float3(0.21, 0.72, 0.07))), lit, 0.35);
    // A speck is never drawn smaller than a twin pixel can show without flicker: wider and as
    // much fainter instead. `fine`: map pixels a twin pixel.
    float fine = 480.0 / f.size.y * (1.0 + d.pull);
    float size = sizes[i] * (1.0 + 0.8 * b.z);
    float drawn = max(size, 0.7 * fine);
    // It turns in the light.
    float glint = 0.6 + 0.4 * sin(t * (0.7 + 1.6 * b.x) + turn.x * 5.0);
    float life = fract(age);
    float shown = smoothstep(0.0, 0.2, life) * smoothstep(1.0, 0.8, life);
    lit *= d.strength * glint * shown * brights[i] * (size * size) / (drawn * drawn);
    if (max(lit.r, max(lit.g, lit.b)) < 0.004) return o;
    // Out to where it has faded to a hundredth.
    o.off = corners[id] * 2.15;
    o.at = at + o.off * drawn;
    float2 seen = o.at - d.camera;
    float2 g = seen + (seen - d.centre) * (1.0 / (1.0 + d.pull) - 1.0);
    float2 twin = (g + f.shift) / float2(GAME_W, 480.0);
    o.position = float4(twin * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    o.lit = lit;
    return o;
}

fragment float4 fragment_dust(DustPoint in [[stage_in]], constant Dust &d [[buffer(0)]]) {
    // Not beyond the map's rim: on the black around it half a speck stood out.
    if (any(in.at < 0.0) || any(in.at >= d.map_size)) discard_fragment();
    return float4(in.lit * exp(-dot(in.off, in.off)), 0.0);
}
