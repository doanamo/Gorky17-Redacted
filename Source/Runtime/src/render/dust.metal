
// --- The floating dust (render/dust.rs, renderer/dust.rs; Runtime/Dust.md) ---
// `camera`, `centre` and `pull` as the view has them (zoom.rs), `cell` the map pixels a texel of
// `light` covers, `screen_depth` a character's depth in the depth twin for each of the camera's.
struct Dust { float2 camera; float2 centre; float2 map_size; float pull; float cell; float strength; float screen_depth; float2 unused; };
// A speck (render/dust/specks.rs, `Drawn`): where it is seen and its radius in game pixels, its
// depth from the camera.
struct Speck { packed_float2 at; float depth; float radius; float bright; };

struct DustPoint {
    float4 position [[position]];
    float2 off;                 // from the speck's middle, in its size
    float2 at;                  // the map point
    float3 lit [[flat]];        // its light
};

// A small square for each speck.
vertex DustPoint vertex_dust(uint id [[vertex_id]], uint speck [[instance_id]], constant Dust &d [[buffer(0)]],
                             constant Fit &f [[buffer(1)]], const device Speck *specks [[buffer(2)]], texture2d<float> light [[texture(0)]]) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    const float2 corners[6] = { float2(-1, -1), float2(1, -1), float2(-1, 1), float2(1, -1), float2(1, 1), float2(-1, 1) };
    // In the dark: a square of no size.
    DustPoint o;
    o.position = float4(-3.0, -3.0, 0.0, 1.0);
    o.off = float2(0.0);
    o.at = float2(0.0);
    o.lit = float3(0.0);
    Speck s = specks[speck];
    float2 g = float2(s.at);
    float2 at = d.camera + g + (g - d.centre) * d.pull;
    float3 lit = light.sample(near_edge, at / (d.cell * float2(light.get_width(), light.get_height())), level(0.0)).rgb;
    lit *= lit;
    // Mostly white: in a lamp's full colour the specks were taken for sparks.
    lit = mix(float3(dot(lit, float3(0.21, 0.72, 0.07))), lit, 0.35);
    // A speck is never drawn smaller than a twin pixel can show without flicker: wider and as
    // much fainter instead. Game pixels a twin pixel.
    float drawn = max(s.radius, 0.7 * 480.0 / f.size.y);
    lit *= d.strength * s.bright * (s.radius * s.radius) / (drawn * drawn);
    if (max(lit.r, max(lit.g, lit.b)) < 0.004) return o;
    // Out to where it has faded to a hundredth.
    o.off = corners[id] * 2.15;
    float2 corner = g + o.off * drawn;
    o.at = d.camera + corner + (corner - d.centre) * d.pull;
    float2 twin = (corner + f.shift) / float2(GAME_W, 480.0);
    o.position = float4(twin * float2(2.0, -2.0) + float2(-1.0, 1.0), clamp(s.depth * d.screen_depth, 0.0, 1.0), 1.0);
    o.lit = lit;
    return o;
}

fragment float4 fragment_dust(DustPoint in [[stage_in]], constant Dust &d [[buffer(0)]]) {
    // Not beyond the map's rim: on the black around it half a speck stood out.
    if (any(in.at < 0.0) || any(in.at >= d.map_size)) discard_fragment();
    return float4(in.lit * exp(-dot(in.off, in.off)), 0.0);
}
