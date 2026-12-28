// --- The squeeze and the fades (render/screen_copies.rs) ---

// Two copied frames mixed. `size.xy`: the frame's size in twin pixels, `z`: the first's share;
// `grey`: which of them are drawn in grey, by the game's own weights.
struct Fade { float4 size; float4 grey; };
fragment float4 fragment_fade(Plain in [[stage_in]], texture2d<float> first [[texture(0)]], texture2d<float> second [[texture(1)]],
                              constant Fade &p [[buffer(0)]]) {
    constexpr sampler s(coord::normalized, filter::linear, address::clamp_to_edge);
    const float3 weights = float3(76.0, 151.0, 28.0) / 255.0;
    float2 at = in.position.xy / p.size.xy;
    float3 a = first.sample(s, at).rgb, b = second.sample(s, at).rgb;
    a = mix(a, float3(dot(a, weights)), p.grey.x);
    b = mix(b, float3(dot(b, weights)), p.grey.y);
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
