// --- The bloom (render/bloom.rs; Runtime/Light.md, "Bloom") ---
// All in linear light (the picture's colours squared). `scale`: a game pixel's size in the twin's pixels;
// `strength`: of the glow; `bodies`: 1 where 3D bodies are drawn (`outlines`).
struct Bloom { float2 scale; float strength; float bodies; };
// One way of a blur: from one look-up to the next (of the picture's 0-1), and how many of those
// steps its spread is.
struct BloomBlur { float2 step; float spread; float unused; };

// The twin at one pixel for each of the game's: the glow is as wide at any resolution, and nothing
// finer than this can flicker in it. In its alpha how much of it is a 3D body, for the colour grade.
fragment float4 fragment_bloom_small(Plain in [[stage_in]], texture2d<float> twin [[texture(0)]],
                                     texture2d<uint> outlines [[texture(1)]], depth2d<float> depth [[texture(2)]], constant Bloom &b [[buffer(0)]]) {
    constexpr sampler blend(coord::pixel, filter::linear, address::clamp_to_edge);
    float2 middle = in.position.xy * b.scale;
    float3 sum = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float3 c = twin.sample(blend, middle + float2(x, y) * b.scale / 3.0).rgb;
            sum += c * c;
        }
    }
    float body = 0.0;
    if (b.bodies != 0.0) {
        uint2 last = uint2(twin.get_width(), twin.get_height()) - 1;
        for (int i = 0; i < 4; i++) body += 0.25 * float(model_at(outlines, depth, min(uint2(middle + (float2(i & 1, i >> 1) - 0.5) * 0.5 * b.scale), last)));
    }
    return float4(sum / 9.0, body);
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

// How far the eye has got used to the light of the place around (0-1), by the mean there, some 60 game pixels
// wide: not at all in the dark parts most pictures are made of, wholly in the lab's lit halls. For the colour
// grade; the bloom gives way sooner (`fragment_bloom_lights`).
static float used_to_light(float3 mean) {
    return smoothstep(0.09, 0.24, max(mean.r, max(mean.g, mean.b)));
}

// What glows: what is far brighter than all around it (a lamp, a screen, a flame), so pale ground and mist
// under wide light do not, and what is nearly white. The brighter the place, the less, and next to nothing in a
// lit hall: its walls would burn out. What is around was looked at before the fires were drawn, so a wide one
// stands out as a small light does. A 3D body is lit, not a light: out of the dark its own colours hardly glow,
// however far they outshine the floor, but the flames drawn over it do (what is brighter than `before` them).
fragment float4 fragment_bloom_lights(Plain in [[stage_in]], texture2d<float> small [[texture(0)]], texture2d<float> around [[texture(1)]],
                                      texture2d<float> place [[texture(2)]], texture2d<float> before [[texture(3)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy / float2(small.get_width(), small.get_height());
    float3 c = small.read(uint2(in.position.xy)).rgb, near = around.sample(blend, at).rgb, wide = place.sample(blend, at).rgb;
    float4 body = before.read(uint2(in.position.xy));
    float lit = max(wide.r, max(wide.g, wide.b));
    float bright = max(c.r, max(c.g, c.b)), usual = max(near.r, max(near.g, near.b));
    float light = max(smoothstep(0.07, 0.36, bright - 2.2 * usual), smoothstep(0.65, 1.0, bright));
    float3 own = body.a * min(c, body.rgb);
    c -= own * mix(0.3, 0.92, smoothstep(0.012, 0.05, lit));
    return float4(c * light * (1.0 - 0.95 * smoothstep(0.04, 0.16, lit)), 1.0);
}

// The glow, near, wider and widest, over the twin.
fragment float4 fragment_apply_bloom(Plain in [[stage_in]], float4 under [[color(0)]], texture2d<float> tight [[texture(0)]],
                                     texture2d<float> wide [[texture(1)]], texture2d<float> widest [[texture(2)]], constant Bloom &b [[buffer(0)]]) {
    constexpr sampler blend(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy / (b.scale * float2(tight.get_width(), tight.get_height()));
    float3 glow = b.strength * (0.18 * tight.sample(blend, at).rgb + 0.22 * wide.sample(blend, at).rgb + 0.25 * widest.sample(blend, at).rgb);
    if (all(glow < 2e-6)) discard_fragment();
    // A grain under one of the picture's 256 levels, against bands in the dark.
    float grain = fract(52.9829189 * fract(dot(floor(in.position.xy), float2(0.06711056, 0.00583715)))) - 0.5;
    float3 c = sqrt(under.rgb * under.rgb + glow);
    return float4(saturate(c + grain / 255.0 * saturate((c - under.rgb) * 255.0)), under.a);
}
