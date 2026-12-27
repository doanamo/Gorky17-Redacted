
// --- The floating dust (render/dust.rs, renderer/dust.rs; Runtime/Dust.md) ---
// `camera`, `centre` and `pull` as the view has them (zoom.rs), `cell` the map pixels a texel of
// `light` covers, `time` in seconds.
struct Dust { float2 camera; float2 centre; float2 map_size; float pull; float cell; float time; float strength; float2 unused; };

static float3 dust_hash(float2 cell, float layer) {
    float3 p = fract(float3(cell.xyx) * float3(0.1031, 0.1030, 0.0973) + layer * 0.371);
    p += dot(p, p.yzx + 33.33);
    return fract((p.xxy + p.yzz) * p.zyx);
}

// The specks' light at a twin pixel, added to the picture. Three layers, each a grid on the map
// with at most one speck a cell, which wanders inside its cell and never reaches its rim: a pixel
// asks its own cell only. The grids drift, each its own slow way.
fragment float4 fragment_dust(Plain in [[stage_in]], constant Dust &d [[buffer(0)]], constant Fit &f [[buffer(1)]],
                              texture2d<float> light [[texture(0)]]) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    // A cell's side, the drift (map pixels a second), the brightness and the specks' least size
    // (map pixels) of each layer. The last is near the camera: few, large, soft and faint.
    const float sides[3] = { 17.0, 26.0, 44.0 };
    const float sizes[3] = { 0.5, 0.65, 1.5 };
    const float2 drifts[3] = { float2(-1.3, 0.7), float2(0.9, 0.5), float2(-0.4, 1.1) };
    const float brights[3] = { 0.8, 1.0, 0.3 };
    float2 g = game_position(in.position.xy, f);
    float2 at = d.camera + g + (g - d.centre) * d.pull;
    // Most pixels have no speck: left out, they cost no write into the twin's samples.
    if (any(at < 0.0) || any(at >= d.map_size)) discard_fragment();
    // A speck is never drawn smaller than a twin pixel can show without flicker: wider and as
    // much fainter instead. Map pixels a twin pixel.
    float fine = 480.0 / f.size.y * (1.0 + d.pull);
    float t = d.time;
    float3 sum = float3(0.0);
    for (int i = 0; i < 3; i++) {
        float side = sides[i];
        float2 p = (at + drifts[i] * t) / side;
        float2 cell = floor(p);
        float3 a = dust_hash(cell, float(i)), b = dust_hash(cell + 57.0, float(i) + 3.0);
        if (a.z > 0.72) continue;
        float2 turn = 6.2832 * a.xy;
        float2 middle = 0.5 + 0.30 * float2(sin(t * (0.21 + 0.30 * b.x) + turn.x), cos(t * (0.17 + 0.30 * b.y) + turn.y))
                            + 0.08 * float2(sin(t * (0.9 + 0.8 * b.y) + turn.y), sin(t * (0.7 + 0.9 * b.x) + turn.x * 3.0));
        float2 off = (fract(p) - middle) * side;
        float size = sizes[i] * (1.0 + 0.8 * b.z);
        float drawn = max(size, 0.7 * fine);
        float shape = exp(-dot(off, off) / (drawn * drawn));
        if (shape < 0.01) continue;
        // It turns in the light, and comes and goes.
        float glint = 0.6 + 0.4 * sin(t * (0.7 + 1.6 * b.x) + turn.x * 5.0);
        float life = fract(t * 0.035 * (0.5 + b.y) + a.x * 7.0);
        float shown = smoothstep(0.0, 0.2, life) * smoothstep(1.0, 0.8, life);
        float3 lit = light.sample(near_edge, (at - off) / (d.cell * float2(light.get_width(), light.get_height()))).rgb;
        lit *= lit;
        // Mostly white: in a lamp's full colour the specks were taken for sparks.
        lit = mix(float3(dot(lit, float3(0.21, 0.72, 0.07))), lit, 0.35);
        sum += lit * (shape * glint * shown * brights[i] * (size * size) / (drawn * drawn));
    }
    sum *= d.strength;
    if (max(sum.r, max(sum.g, sum.b)) < 0.002) discard_fragment();
    return float4(sum, 0.0);
}
