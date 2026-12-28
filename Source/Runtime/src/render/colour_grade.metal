// --- The colour grade (render/colour_grade.rs; Runtime/Light.md, "Colour grade") ---
// The twin's colours, `strength` times graded: lit parts a little brighter and a trace warmer, dull colours
// richer, vivid ones hardly. The darks keep their brightness, and nothing turns bluer.
fragment float4 fragment_colour_grade(Plain in [[stage_in]], float4 under [[color(0)]], constant float &strength [[buffer(0)]]) {
    float3 c = under.rgb;
    float y = dot(c, float3(0.2126, 0.7152, 0.0722));
    float lit = smoothstep(0.20, 0.50, y);
    c *= 1.0 + strength * 0.20 * lit * (1.0 - smoothstep(0.60, 1.0, y));
    c *= mix(float3(1.0), float3(1.02, 1.0, 0.97), saturate(strength) * lit);
    float most = max(c.r, max(c.g, c.b)), least = min(c.r, min(c.g, c.b));
    float vivid = most > 0.0 ? (most - least) / most : 0.0;
    y = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = mix(float3(y), c, 1.0 + strength * 0.30 * (1.0 - vivid));
    return float4(saturate(c), under.a);
}
