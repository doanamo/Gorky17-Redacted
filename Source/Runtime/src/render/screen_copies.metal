// --- The squeeze and the fades (render/screen_copies.rs) ---

// A copied frame's colour in its `tint` (screen_copies.rs, `Tint`: 0 as it is, 1 grey, 2 red), by
// the game's own weights: it takes red for the brightest channel.
static float3 tinted(float3 c, float tint) {
    float light = dot(c, float3(151.0, 76.0, 28.0) / 256.0);
    return tint == 0.0 ? c : tint == 1.0 ? float3(light) : float3(light, 0.0, 0.0);
}

// Two copied frames mixed. `size.xy`: their size in twin pixels, `z`: the first's share, `w`:
// their left edge, black beside them; `tints.xy`: their tints.
struct Fade { float4 size; float4 tints; };
fragment float4 fragment_fade(Plain in [[stage_in]], texture2d<float> first [[texture(0)]], texture2d<float> second [[texture(1)]],
                              constant Fade &p [[buffer(0)]]) {
    constexpr sampler s(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 at = float2(in.position.x - p.size.w, in.position.y) / p.size.xy;
    if (p.size.w > 0.0 && (at.x < 0.0 || at.x >= 1.0)) return float4(0.0, 0.0, 0.0, 1.0);
    float3 a = tinted(first.sample(s, at).rgb, p.tints.x), b = tinted(second.sample(s, at).rgb, p.tints.y);
    return float4(mix(b, a, p.size.z), 1.0);
}

// The copied frame stretched sideways, each game row with a gap between its two halves (`rows`).
// `place.xy`: twin pixels a game pixel, `z`: the picture's column at the left edge, `w`: its
// columns one game pixel covers; `frame.x`: the frame's width.
struct SqueezeFrame { float4 place; float4 frame; };
fragment float4 fragment_squeeze(Plain in [[stage_in]], texture2d<float> picture [[texture(0)]],
                                 constant SqueezeFrame &p [[buffer(0)]], constant uint2 *rows [[buffer(1)]]) {
    constexpr sampler s(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy / p.place.xy;
    uint2 gap = rows[min(uint(at.y), 479u)];
    if ((at.x >= float(gap.x) && at.x < float(gap.y)) || at.x >= p.frame.x) discard_fragment();
    return float4(picture.sample(s, float2((p.place.z + at.x * p.place.w) / p.frame.x, at.y / 480.0)).rgb, 1.0);
}
