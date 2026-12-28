// --- The bloom (render/bloom.rs; Runtime/Light.md, "Bloom") ---
// All in linear light (the picture's colours squared). `scale`: a game pixel's size in the twin's pixels;
// `strength`: of the glow.
struct Bloom { float2 scale; float strength; float unused; };
// One way of a blur: from one look-up to the next (of the picture's 0-1), and how many of those
// steps its spread is.
struct BloomBlur { float2 step; float spread; float unused; };

// The twin at one pixel for each of the game's: the glow is as wide at any resolution, and nothing
// finer than this can flicker in it.
fragment float4 fragment_bloom_small(Plain in [[stage_in]], texture2d<float> twin [[texture(0)]], constant Bloom &b [[buffer(0)]]) {
    constexpr sampler blend(coord::pixel, filter::linear, address::clamp_to_edge);
    float2 middle = in.position.xy * b.scale;
    float3 sum = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float3 c = twin.sample(blend, middle + float2(x, y) * b.scale / 3.0).rgb;
            sum += c * c;
        }
    }
    return float4(sum / 9.0, 1.0);
}

fragment float4 fragment_bloom_blur(Plain in [[stage_in]], texture2d<float> from [[texture(0)]], texture2d<float> into [[texture(1)]],
                                    constant BloomBlur &b [[buffer(0)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy / float2(into.get_width(), into.get_height());
    int reach = int(ceil(2.5 * b.spread));
    float3 sum = 0.0;
    float all = 0.0;
    for (int i = -reach; i <= reach; i++) {
        float w = exp(-0.5 * float(i * i) / (b.spread * b.spread));
        sum += w * from.sample(blend, at + float(i) * b.step).rgb;
        all += w;
    }
    return float4(sum / all, 1.0);
}

// What glows: what is far brighter than all around it (a lamp, a screen), so pale ground and mist
// under wide light do not, and faintly what is nearly white however wide it is (a fire). The brighter a
// place is, the less: a lamp in a lit room stands out of nothing, and its walls would burn out.
fragment float4 fragment_bloom_lights(Plain in [[stage_in]], texture2d<float> small [[texture(0)]], texture2d<float> around [[texture(1)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float3 c = small.read(uint2(in.position.xy)).rgb;
    float3 near = around.sample(blend, in.position.xy / float2(small.get_width(), small.get_height())).rgb;
    float bright = max(c.r, max(c.g, c.b)), usual = max(near.r, max(near.g, near.b));
    float light = max(smoothstep(0.07, 0.36, bright - 2.2 * usual), 0.4 * smoothstep(0.65, 1.0, bright));
    return float4(c * light * (1.0 - 0.85 * smoothstep(0.06, 0.30, usual)), 1.0);
}

// The glow, near, wider and widest, over the twin.
fragment float4 fragment_apply_bloom(Plain in [[stage_in]], float4 under [[color(0)]], texture2d<float> tight [[texture(0)]],
                                     texture2d<float> wide [[texture(1)]], texture2d<float> widest [[texture(2)]], constant Bloom &b [[buffer(0)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy / (b.scale * float2(tight.get_width(), tight.get_height()));
    float3 glow = b.strength * (0.14 * tight.sample(blend, at).rgb + 0.17 * wide.sample(blend, at).rgb + 0.19 * widest.sample(blend, at).rgb);
    if (all(glow < 2e-6)) discard_fragment();
    // A grain under one of the picture's 256 levels, against bands in the dark.
    float grain = fract(52.9829189 * fract(dot(floor(in.position.xy), float2(0.06711056, 0.00583715)))) - 0.5;
    // Into what is left up to white, so nothing bright burns out.
    float3 was = under.rgb * under.rgb;
    float3 c = sqrt(was + glow * (1.0 - was));
    return float4(saturate(c + grain / 255.0 * saturate((c - under.rgb) * 255.0)), under.a);
}
