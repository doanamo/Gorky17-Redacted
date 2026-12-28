// --- The colour grade (render/colour_grade.rs; Runtime/Light.md, "Colour grade") ---
// The twin's colours, `values.x` times graded: the darker parts deeper and what is lit in the dark brighter,
// so it stands out, a trace of warmth in the light, dull colours richer, vivid ones hardly. Where the place
// around is bright (`used_to_light`, bloom.metal) what is lit gets a little dimmer instead, as to an eye used to
// it, or it glares. The mist's and the haze's thin grey over what is painted black gets darker, but far
// less on the 3D bodies (`small.a`), or those who stand in shadow vanish. Nothing turns bluer.
// `values.yz`: the twin's size; `w`: how strong the vignette is, the picture's edges darker than its middle.
fragment float4 fragment_colour_grade(Plain in [[stage_in]], float4 under [[color(0)]], texture2d<float> place [[texture(0)]],
                                      texture2d<float> small [[texture(1)]],
                                      constant float4 &values [[buffer(0)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float strength = values.x;
    float3 c = under.rgb;
    float y = dot(c, float3(0.2126, 0.7152, 0.0722));
    float lit = smoothstep(0.20, 0.50, y), used = used_to_light(place.sample(blend, in.position.xy / values.yz).rgb);
    float body = small.sample(blend, in.position.xy / values.yz).a;
    // Fading out toward black: the deepest shadows have few levels, and pulled down they would become one.
    c *= 1.0 - strength * mix(0.11, 0.02, body) * smoothstep(0.0, 0.05, y) * (1.0 - smoothstep(0.05, 0.16, y));
    c *= 1.0 - strength * mix(0.10, 0.06, body) * smoothstep(0.02, 0.10, y) * (1.0 - smoothstep(0.15, 0.36, y));
    c *= 1.0 + strength * lit * mix(0.20 * (1.0 - smoothstep(0.60, 1.0, y)), -0.10, used);
    c *= mix(float3(1.0), float3(1.01, 1.0, 0.97), saturate(strength) * lit);
    float most = max(c.r, max(c.g, c.b)), least = min(c.r, min(c.g, c.b));
    float vivid = most > 0.0 ? (most - least) / most : 0.0;
    y = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = mix(float3(y), c, 1.0 + strength * 0.30 * (1.0 - vivid));
    // Round the middle of what the panel leaves to be seen.
    float2 off = (in.position.xy / values.yz - float2(0.5, 0.43)) * 2.0;
    c *= 1.0 - saturate(values.w * mix(0.32, 0.12, body) * smoothstep(0.45, 1.45, length(off)));
    // A grain of under one of the picture's 256 levels, against bands in the dark.
    float grain = fract(52.9829189 * fract(dot(floor(in.position.xy), float2(0.06711056, 0.00583715)))) - 0.5;
    c += grain / 255.0 * saturate(y * 128.0);
    return float4(saturate(c), under.a);
}
