
// --- The ground mist (render/mist.rs; Runtime/Mist.md) ---
// `view`: the camera's whole-pixel position and the frame's middle; `map`: the map's size, the
// zoom's pull and the kind of ground (0 none); `ground`: z0, height, focal, rise and `pitch`: its
// sine and cosine (all as `location_place` takes them), then 1 / the pattern's unit and the side of
// a cell of `glow` in map pixels. `drift`: how far the two layers of wisps have gone (x) and
// changed (y), in periods of the pattern; `warp`: the same for what bends them, and the way they
// go over the ground. `body`: the strength, how high the mist stands (the height where a third is
// left), how far over the ground it counts as on it, and `--ground-mist-debug`. `flow`: the
// characters' wake (`flow`'s corner in map pixels and 1 / its size there; z 0: none). `tone`: the
// night's own light on it (linear) and how much of the painted light it takes. `more`: the lights'
// count, how far the wake moves the wisps for a texel of 1 (map pixels), how much the mist hides
// of what lies in it, and how near two depths are one surface. The lights (render/lights.rs):
// place and height, 1 / their reach squared; colour (linear).
#define MIST_LIGHTS 8
struct Mist {
    float4 view; float4 map; float4 ground; float4 pitch; float4 drift; float4 warp; float4 body; float4 flow; float4 tone; float4 more;
    float4 light_at[MIST_LIGHTS]; float4 light_colour[MIST_LIGHTS];
};

// The mist over what a twin pixel shows, at depth `d`: its colour times how much of it there is,
// and how much it hides (premultiplied, for the twin's gamma-encoded colours). The mist lies on
// the ground and thins out upward, so a pixel has as much of it as the mist above its place: all
// on the ground, little at a character's knees. Wisps: two layers of the pattern stretched along
// the drift, each going at its own pace and bent by a third, so they change shape on their way.
static float4 mist_at(float2 pixel, float d, constant Mist &m, constant Fit &f,
                      texture2d<float> pattern, texture2d<float> glow, texture2d<float> flow) {
    if (m.map.w == 0.0 || d >= 1.0) return float4(0.0);
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    float2 g = game_position(pixel, f);
    float2 at, below, place; float up;
    location_place(g, d, m.view.xy, m.view.zw, m.map.xy, m.map.z, m.map.w, m.ground.x, m.ground.y, m.ground.z,
                   m.pitch.x, m.pitch.y, m.ground.w, at, below, place, up);
    // None beyond the map: the camera goes below its last rows, where the panel lies.
    if (any(at < 0.0) || any(at > m.map.xy)) return float4(0.0);
    // Nothing so far above the ground (most of a wall, a character from the waist up).
    if (up - m.body.z > 8.0 * m.body.y && m.body.w != 1.0) return float4(0.0);
    // The wake: how far the mist here was carried (map pixels), and how much of it is left.
    float3 wake = float3(0.0, 0.0, 1.0);
    if (m.flow.z > 0.0) {
        float4 t = flow.sample(near_edge, (below - m.flow.xy) * m.flow.zw);
        wake = float3((t.xy - 0.5) * 2.0 * m.more.y, t.z * 2.0);
    }
    // The wake alone: carried to the right redder, down the picture greener, thinned darker.
    if (m.body.w == 4.0) return float4(0.5 + 0.5 * wake.xy / m.more.y, 0.5 * wake.z, 1.0);
    float2 q = place * m.pitch.z - float2(wake.x, -wake.y / m.pitch.x) / 640.0;
    float2 s = float2(dot(q, m.warp.zw), dot(q, float2(-m.warp.w, m.warp.z)));
    float2 bend = float2(pattern.sample(repeated, s * float2(0.45, 0.8) + m.warp.xy).r,
                         pattern.sample(repeated, s.yx * float2(0.7, 0.4) + 0.37 - 0.6 * m.warp.yx).r) - 0.5;
    s += 0.30 * bend;
    float wide = pattern.sample(repeated, s * float2(0.8, 2.3) + m.drift.xy).r;
    float fine = pattern.sample(repeated, s * float2(1.9, 5.2) + m.drift.zw).r;
    float wisp = smoothstep(0.30, 0.74, 0.68 * wide + 0.32 * fine);
    // Higher where a wisp is, so the top is feathered; a little is everywhere.
    float tall = m.body.y * (0.45 + 1.1 * wisp);
    float h = max(up - m.body.z, 0.0);
    // The painted light around, and how much is painted there at all.
    float4 painted = glow.sample(near_edge, below / (m.pitch.w * float2(glow.get_width(), glow.get_height())));
    // None far under the ground (an opening in a wall, a pit), nor on the black around the scenery.
    float amount = (0.22 + 0.78 * wisp) * exp(-h / tall) * wake.z * smoothstep(-6.0, -3.0, up / m.body.y) * smoothstep(0.25, 0.75, painted.a);
    float a = 1.0 - exp(-m.body.x * amount);
    if (m.body.w == 1.0) {
        // Heights: under the ground blue, in the mist's reach green to yellow, above it red.
        float k = up / m.body.y;
        return float4(k < -0.5 ? float3(0.1, 0.2, 0.9) : (k < 3.0 ? float3(saturate(k / 3.0), 0.8, 0.1) : float3(0.8, 0.15, 0.1)), 0.7);
    }
    if (m.body.w == 2.0) return float4(float3(a), 1.0);
    float3 c = m.tone.rgb + m.tone.w * painted.rgb * painted.rgb;
    float3 here = float3(place, min(up, tall));
    for (int i = 0; i < int(m.more.x); i++) {
        float3 to = m.light_at[i].xyz - here;
        float far = 1.0 + dot(to, to) * m.light_at[i].w;
        c += m.light_colour[i].rgb / (far * far);
    }
    if (m.body.w == 3.0) return float4(pow(1.0 - exp(-c), float3(1.0 / 2.2)), 1.0);
    return float4(pow(1.0 - exp(-c), float3(1.0 / 2.2)) * a, a * m.more.z);
}

// Whether a pixel lies well above the mist (`mist_at` gives none there): asked before its depth is
// evened out.
static bool mist_above(float2 pixel, float d, constant Mist &m, constant Fit &f) {
    float2 at, below, place; float up;
    location_place(game_position(pixel, f), d, m.view.xy, m.view.zw, m.map.xy, m.map.z, m.map.w, m.ground.x, m.ground.y, m.ground.z,
                   m.pitch.x, m.pitch.y, m.ground.w, at, below, place, up);
    return up - m.body.z > 10.0 * m.body.y && m.body.w != 1.0;
}

// The mist at every Nth twin pixel (texel i: twin pixel N i + N / 2), with that pixel's depth for
// `fragment_mist_upscale`. The depth is evened out over the surface around it: the scenery's
// depths come in steps, which would show as steps in the mist's height.
struct MistLow { float4 mist [[color(0)]]; float depth [[color(1)]]; };
fragment MistLow fragment_mist_low(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]],
                                   texture2d<float> pattern [[texture(1)]], texture2d<float> glow [[texture(2)]],
                                   texture2d<float> flow [[texture(3)]], constant Mist &m [[buffer(0)]],
                                   constant Fit &f [[buffer(1)]], constant float &scale [[buffer(2)]]) {
    float2 pixel = floor(in.position.xy) * scale + floor(scale * 0.5);
    float d = DEPTH_READ(uint2(pixel), 0);
    MistLow o;
    o.depth = d;
    o.mist = float4(0.0);
    if (d >= 1.0 || mist_above(pixel + 0.5, d, m, f)) return o;
    // Mostly up and down the picture, as the steps run across it: up to 5 game pixels, the nearer
    // the more, each only if it is within a step or two of this depth.
    float2 per = f.size / float2(GAME_W, 480.0);
    const float3 around[6] = { float3(0.9, 1.6, 1.0), float3(-0.9, -1.6, 1.0), float3(-0.9, 3.2, 0.65), float3(0.9, -3.2, 0.65),
                               float3(0.0, 4.9, 0.3), float3(0.0, -4.9, 0.3) };
    float sum = d, count = 1.0;
    for (int i = 0; i < 6; i++) {
        float t = DEPTH_READ(uint2(clamp(pixel + around[i].xy * per, float2(0.0), f.size - 1.0)), 0);
        if (abs(t - d) < m.more.w * (1.0 + 0.35 * abs(around[i].y))) { sum += around[i].z * t; count += around[i].z; }
    }
    o.mist = mist_at(pixel + 0.5, sum / count, m, f, pattern, glow, flow);
    return o;
}

// The low mist scaled up to every twin pixel, as `fragment_light_upscale` does the light: only
// from the low texels on this pixel's surface, so a leg's mist doesn't bleed onto the ground
// behind it.
fragment float4 fragment_mist_upscale(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]],
                                      texture2d<float> low [[texture(1)]], texture2d<float> low_depth [[texture(2)]],
                                      constant float &scale [[buffer(0)]]) {
    constexpr sampler linear(coord::normalized, filter::linear, address::clamp_to_edge);
    float d = DEPTH_READ(uint2(in.position.xy), 0);
    float2 size = float2(low.get_width(), low.get_height());
    float2 t = (in.position.xy - floor(scale * 0.5) - 0.5) / scale;
    float2 i0 = floor(t), w = t - i0;
    // The four around, as `gather` gives them: below left, below right, above right, above left.
    float4 gaps = abs(low_depth.gather(linear, (i0 + 1.0) / size) - d);
    float4 c;
    if (all(gaps < 0.002)) {
        c = low.sample(linear, (t + 0.5) / size);
    } else {
        int2 last = int2(size) - 1;
        const int2 corner[4] = { int2(0, 1), int2(1, 1), int2(1, 0), int2(0, 0) };
        float4 sum = float4(0.0), nearest = float4(0.0);
        float weight = 0.0, nearest_gap = 1e9;
        for (int k = 0; k < 4; k++) {
            float4 v = low.read(uint2(clamp(int2(i0) + corner[k], int2(0), last)));
            float b = (corner[k].x == 0 ? 1.0 - w.x : w.x) * (corner[k].y == 0 ? 1.0 - w.y : w.y);
            if (gaps[k] < 0.002) { sum += b * v; weight += b; }
            if (gaps[k] < nearest_gap) { nearest_gap = gaps[k]; nearest = v; }
        }
        c = weight > 0.0 ? sum / weight : nearest;
    }
    // A grain of under one of the picture's 256 levels keeps the mist's faint slopes from showing as bands.
    float grain = fract(52.9829189 * fract(dot(floor(in.position.xy), float2(0.06711056, 0.00583715)))) - 0.5;
    c.rgb = max(c.rgb + grain / 255.0 * saturate(c.a * 40.0), 0.0);
    return c;
}

// The mist over the twin, the first draw of its next pass after the light (`Renderer::apply_mist`):
// blended as premultiplied.
fragment float4 fragment_apply_mist(Plain in [[stage_in]], texture2d<float> mist [[texture(0)]]) {
    return mist.read(uint2(in.position.xy));
}
