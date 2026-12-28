// --- The colour grade (render/colour_grade.rs; Runtime/Light.md, "Colour grade") ---
// The twin's colours, `strength` times graded: the darker parts deeper, so what is lit stands out, a trace of
// warmth in the light, dull colours richer, vivid ones hardly. What is lit gets no brighter, or a bright room
// glares, and what is nearly black stays, or those who stand in shadow vanish. Nothing turns bluer.
fragment float4 fragment_colour_grade(Plain in [[stage_in]], float4 under [[color(0)]], constant float &strength [[buffer(0)]]) {
    float3 c = under.rgb;
    float y = dot(c, float3(0.2126, 0.7152, 0.0722));
    c *= 1.0 - strength * 0.16 * smoothstep(0.02, 0.10, y) * (1.0 - smoothstep(0.15, 0.36, y));
    c *= mix(float3(1.0), float3(1.01, 1.0, 0.97), saturate(strength) * smoothstep(0.20, 0.50, y));
    float most = max(c.r, max(c.g, c.b)), least = min(c.r, min(c.g, c.b));
    float vivid = most > 0.0 ? (most - least) / most : 0.0;
    y = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = mix(float3(y), c, 1.0 + strength * 0.30 * (1.0 - vivid));
    return float4(saturate(c), under.a);
}
