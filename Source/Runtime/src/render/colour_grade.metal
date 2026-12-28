// --- The colour grade (render/colour_grade.rs; Runtime/Light.md, "Colour grade") ---
// The twin's colours, `values.x` times graded: the darker parts deeper and what is lit in the dark brighter,
// so it stands out, a trace of warmth in the light, dull colours richer, vivid ones hardly. Where the place
// around is bright (`used_to_light`, bloom.metal) what is lit gets a little dimmer instead, as to an eye used to
// it, or it glares. What is nearly black stays, or those who stand in shadow vanish. Nothing turns bluer.
// `values.yz`: the twin's size.
fragment float4 fragment_colour_grade(Plain in [[stage_in]], float4 under [[color(0)]], texture2d<float> place [[texture(0)]],
                                      constant float4 &values [[buffer(0)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float strength = values.x;
    float3 c = under.rgb;
    float y = dot(c, float3(0.2126, 0.7152, 0.0722));
    float lit = smoothstep(0.20, 0.50, y), used = used_to_light(place.sample(blend, in.position.xy / values.yz).rgb);
    c *= 1.0 - strength * 0.16 * smoothstep(0.02, 0.10, y) * (1.0 - smoothstep(0.15, 0.36, y));
    c *= 1.0 + strength * lit * mix(0.20 * (1.0 - smoothstep(0.60, 1.0, y)), -0.10, used);
    c *= mix(float3(1.0), float3(1.01, 1.0, 0.97), saturate(strength) * lit);
    float most = max(c.r, max(c.g, c.b)), least = min(c.r, min(c.g, c.b));
    float vivid = most > 0.0 ? (most - least) / most : 0.0;
    y = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = mix(float3(y), c, 1.0 + strength * 0.30 * (1.0 - vivid));
    return float4(saturate(c), under.a);
}
