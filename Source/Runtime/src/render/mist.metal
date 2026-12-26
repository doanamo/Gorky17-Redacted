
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
// place and height, 1 / their reach squared; colour (linear). `standing`: how many characters'
// `feet` follow: where on screen (game pixels), and how much deeper the scenery under them is than
// the character there.
#define MIST_LIGHTS 8
#define MIST_FEET 16
// The billows' tops, in heights of the haze (`body.y`), and the steps through the mist.
#define MIST_TOP 4.0
#define MIST_STEPS 6
// The sheet's height where it is thinnest, as a share of the crests', and the way to the light
// over the ground, as far as the relief is taken over (the pattern's units).
#define MIST_LOW 0.38
#define MIST_SUN float2(0.012, 0.016)
struct Mist {
    float4 view; float4 map; float4 ground; float4 pitch; float4 drift; float4 warp; float4 body; float4 flow; float4 tone; float4 more;
    float4 light_at[MIST_LIGHTS]; float4 light_colour[MIST_LIGHTS];
    float4 standing; float4 feet[MIST_FEET];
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
    // Nothing above the mist (most of a wall, a character from the knees up).
    if (up - m.body.z >= MIST_TOP * m.body.y && m.body.w != 1.0) return float4(0.0);
    // The wake: how far the mist here was carried (map pixels), and how much of it is left.
    float3 wake = float3(0.0, 0.0, 1.0);
    if (m.flow.z > 0.0) {
        float4 t = flow.sample(near_edge, (below - m.flow.xy) * m.flow.zw);
        wake = float3((t.xy - 0.5) * 2.0 * m.more.y, t.z * 2.0);
    }
    // The wake alone: carried to the right redder, down the picture greener, thinned darker.
    if (m.body.w == 4.0) return float4(0.5 + 0.5 * wake.xy / m.more.y, 0.5 * wake.z, 1.0);
    // The painted light around, and how much is painted there at all.
    float4 painted = glow.sample(near_edge, below / (m.pitch.w * float2(glow.get_width(), glow.get_height())));
    // None far under the ground (an opening in a wall, a pit), nor on the black around the scenery.
    float gate = wake.z * smoothstep(-6.0, -3.0, up / m.body.y) * smoothstep(0.25, 0.75, painted.a);
    // Thinner where the painting is dark: there the pale mist shows at once, and as dense as on
    // lit ground, where it must be dense to be seen at all, it would take the place over.
    gate *= mix(0.55, 1.0, smoothstep(0.02, 0.16, dot(painted.rgb * painted.rgb, float3(0.2126, 0.7152, 0.0722))));
    if (m.body.w == 1.0) {
        // Heights: under the ground blue, in the mist's reach green to yellow, above it red.
        float k = up / m.body.y;
        return float4(k < -0.5 ? float3(0.1, 0.2, 0.9) : (k < MIST_TOP ? float3(saturate(k / MIST_TOP), 0.8, 0.1) : float3(0.8, 0.15, 0.1)), 0.7);
    }
    // The light it is in: the night's, the painted light's and the lights of attacks and fire.
    float3 c = m.tone.rgb + m.tone.w * painted.rgb * painted.rgb;
    float3 here = float3(place, clamp(up, 0.0, m.body.y));
    for (int i = 0; i < int(m.more.x); i++) {
        float3 to = m.light_at[i].xyz - here;
        float far = 1.0 + dot(to, to) * m.light_at[i].w;
        c += m.light_colour[i].rgb / (far * far);
    }
    if (m.body.w == 3.0) return float4(pow(1.0 - exp(-c), float3(1.0 / 2.2)), 1.0);
    // The way to the camera from here, over the ground for each unit of height: a walking map is seen
    // from one side everywhere, a battle's picture from its camera's place.
    float2 lean = m.map.w == 2.0 ? float2(0.0, -m.pitch.y / m.pitch.x) : -place / max(m.ground.y - up, 1e-4);
    float2 carried = float2(wake.x, -wake.y / m.pitch.x) / 640.0;
    float2 along = m.warp.zw, across = float2(-m.warp.w, m.warp.z);
    // What bends the wisps, once: it changes little over the few steps.
    float2 q = place * m.pitch.z - carried;
    float2 s0 = float2(dot(q, along), dot(q, across));
    float2 bend = 0.30 * (float2(pattern.sample(repeated, s0 * float2(0.45, 0.8) + m.warp.xy).r,
                                 pattern.sample(repeated, s0.yx * float2(0.7, 0.4) + 0.37 - 0.6 * m.warp.yx).r) - 0.5);
    // The mist is a sheet over the ground with a top of its own: `MIST_LOW` of its full height where
    // it is thinnest, all of it on a wisp's crest. How high it stands at a place (0 to 1):
    #define MIST_CREST(at) (MIST_LOW + (1.0 - MIST_LOW) * smoothstep(0.32, 0.72, \
        0.64 * pattern.sample(repeated, (at) * float2(1.3, 3.2) + m.drift.xy).r + 0.36 * pattern.sample(repeated, (at) * float2(3.0, 7.0) + m.drift.zw).r))
    // Through it from the highest crest down to what is seen, a few steps along the way to the
    // camera: at each the sheet of the place the way passes over, dense at its foot and
    // thinning out over most of its height to its top. Front to back: what is nearer hides what is behind, so a crest
    // stands before the ground beyond it and before the shins of who stands in it.
    float top = MIST_TOP * m.body.y, from = max(up - m.body.z, 0.0);
    float stride = (top - from) / float(MIST_STEPS);
    float lit = 0.0, left = 1.0;
    for (int i = 0; i < MIST_STEPS; i++) {
        float z = top - (float(i) + 0.5) * stride;
        float2 p = (place + lean * (z - up)) * m.pitch.z - carried;
        float2 s = float2(dot(p, along), dot(p, across)) + bend;
        float crest = top * MIST_CREST(s);
        float inside = 1.0 - smoothstep(0.3 * crest, crest, z);
        float a = 1.0 - exp(-m.body.x * gate * inside * stride / m.body.y);
        // Brighter toward its top, which the light reaches, than deep in it.
        lit += left * a * mix(0.62, 1.1, saturate(z / crest));
        left *= 1.0 - a;
    }
    // Its top has a relief: a slope that rises toward the light is brighter, one that falls away
    // from it darker. The painting tells no direction, so the light stands to the upper right.
    float2 s1 = s0 + bend;
    float slope = MIST_CREST(s1 + float2(dot(MIST_SUN, along), dot(MIST_SUN, across))) - MIST_CREST(s1);
    lit *= 1.0 - 1.6 * clamp(slope, -0.3, 0.3);
    float a = 1.0 - left;
    if (m.body.w == 2.0) return float4(float3(a), 1.0);
    if (a <= 0.0) return float4(0.0);
    return float4(pow(1.0 - exp(-c * lit / a), float3(1.0 / 2.2)) * a, a * m.more.z);
}

// Whether a pixel lies well above the mist (`mist_at` gives none there): asked before its depth is
// evened out.
static bool mist_above(float2 pixel, float d, constant Mist &m, constant Fit &f) {
    float2 at, below, place; float up;
    location_place(game_position(pixel, f), d, m.view.xy, m.view.zw, m.map.xy, m.map.z, m.map.w, m.ground.x, m.ground.y, m.ground.z,
                   m.pitch.x, m.pitch.y, m.ground.w, at, below, place, up);
    return up - m.body.z > 1.3 * MIST_TOP * m.body.y && m.body.w != 1.0;
}

// The mist at every Nth twin pixel (texel i: twin pixel N i + N / 2), with that pixel's depth for
// `fragment_mist_upscale`. The depth is evened out over the surface around it: the scenery's
// depths come in steps, which would show as steps in the mist's height.
struct MistLow { float4 mist [[color(0)]]; float depth [[color(1)]]; };
fragment MistLow fragment_mist_low(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]],
                                   texture2d<float> pattern [[texture(1)]], texture2d<float> glow [[texture(2)]],
                                   texture2d<float> flow [[texture(3)]], constant Mist &m [[buffer(0)]],
                                   constant Fit &f [[buffer(1)]], constant float &scale [[buffer(2)]],
                                   const device float *scenery [[buffer(3)]]) {
    float2 pixel = floor(in.position.xy) * scale + floor(scale * 0.5);
    float d = DEPTH_READ(uint2(pixel), 0);
    MistLow o;
    o.depth = d;
    o.mist = float4(0.0);
    if (d >= 1.0) return o;
    // A character (nearer than the scenery here) stands at a depth a little off the ground's under
    // it, each at its own: moved by that of the feet nearest on screen, the nearer the more, it
    // stands on the ground, and the mist is around its legs and not under them.
    float2 g = game_position(pixel + 0.5, f);
    uint2 gp = game_pixel(g);
    float stand = 0.0;
    if (m.standing.x > 0.0 && d < scenery[gp.y * GAME_COLS + gp.x] - 0.0005) {
        float all = 0.0;
        for (int i = 0; i < int(m.standing.x); i++) {
            float2 to = m.feet[i].xy - (g - 0.5);
            float w = 1.0 / (dot(to, to) * dot(to, to) + 1.0);
            stand += w * m.feet[i].z;
            all += w;
        }
        stand /= all;
    }
    if (mist_above(pixel + 0.5, d + stand, m, f)) return o;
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
    o.mist = mist_at(pixel + 0.5, sum / count + stand, m, f, pattern, glow, flow);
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
