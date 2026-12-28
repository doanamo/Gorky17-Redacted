
// --- The light of attacks and fire (render/effect_lights.rs, renderer/effect_lights.rs) ---

#define EFFECT_CUBES 2      // CUBES in effect_lights.rs
#define EFFECT_MOST 8       // MOST in lights.rs
// All in metres of the camera's space (`metres`: what one is along each of its axes).
struct EffectLights {
    packed_float3 metres; float count;
    packed_float3 up; float strength;
    float near; float far; float shows[EFFECT_CUBES];   // what the cubes see, and how much of each one's shadows shows
    float4 place[EFFECT_MOST];                          // w: 1 / its reach
    float4 colour[EFFECT_MOST];                         // w: its cube, below 0 none
};

// The casters around each light that has a cube, one instance for each side of each cube: only their faces
// turned from the light, as in the shadow maps (render/shadows/map.rs), so no body shades itself where it is lit.
struct EffectCaster { float4 position [[position]]; uint side [[render_target_array_index]]; };
vertex EffectCaster vertex_effect_cube(uint id [[vertex_id]], uint instance [[instance_id]], const device float4 *points [[buffer(0)]],
                                       constant EffectLights &e [[buffer(1)]]) {
    uint cube = instance / 6, side = instance % 6;
    EffectCaster o;
    o.side = instance;
    o.position = float4(0.0, 0.0, -1.0, 1.0);      // cut away
    int light = -1;
    for (int i = 0; i < int(e.count); i++) if (e.colour[i].w == float(cube)) light = i;
    if (light < 0 || (uint(points[id].w) >> cube & 1) != 0) return o;
    float3 from = e.place[light].xyz;
    uint first = id - id % 3;
    float3 a = points[first].xyz - from, b = points[first + 1].xyz - from, c = points[first + 2].xyz - from;
    if (dot(cross(b - a, c - a), a) < 0.0) return o;
    float3 p = points[id].xyz - from;
    // A cube's sides as Metal looks them up: right, down and ahead.
    float3 q = side == 0 ? float3(-p.z, -p.y, p.x) : side == 1 ? float3(p.z, -p.y, -p.x) : side == 2 ? float3(p.x, p.z, p.y)
             : side == 3 ? float3(p.x, -p.z, -p.y) : side == 4 ? float3(p.x, -p.y, p.z) : float3(-p.x, -p.y, -p.z);
    float deep = e.far / (e.far - e.near);
    o.position = float4(q.x, -q.y, deep * (q.z - e.near), q.z);
    return o;
}

// How much of a light reaches `p`, `way` from the light: a few looks around, further apart the further off, as
// a flash is no point.
constant float2 EFFECT_LOOKS[12] = {
    float2(-0.326, -0.406), float2(-0.840, -0.074), float2(-0.696, 0.457), float2(-0.203, 0.621), float2(0.962, -0.195), float2(0.473, -0.480),
    float2(0.519, 0.767), float2(0.185, -0.893), float2(0.507, 0.064), float2(0.896, 0.412), float2(-0.322, -0.933), float2(-0.792, -0.598),
};
static float effect_shadow(depthcube_array<float> cubes, uint cube, float3 way, constant EffectLights &e) {
    constexpr sampler lit(filter::linear, compare_func::less_equal);
    float away = length(way);
    float3 to = way / max(away, 1e-4);
    float3 aside = normalize(cross(to, abs(to.y) < 0.9 ? float3(0.0, 1.0, 0.0) : float3(1.0, 0.0, 0.0))), over = cross(to, aside);
    float wide = 0.012 + 0.012 * away, sum = 0.0;
    for (int i = 0; i < 12; i++) {
        float3 at = way + (aside * EFFECT_LOOKS[i].x + over * EFFECT_LOOKS[i].y) * wide;
        float3 sides = abs(at);
        float ahead = max(max3(sides.x, sides.y, sides.z) - 0.02, e.near);
        sum += cubes.sample_compare(lit, at, cube, e.far / (e.far - e.near) * (1.0 - e.near / ahead));
    }
    return sum / 12.0;
}

// How much of a light reaches `p` past the painted scenery: steps along the way to it (`to`, `away` long), each
// looked up in the scenery's depths. What is seen there hides the light where the way runs behind it, but no deeper
// than such things are thick: only their fronts are known, and further behind the way is free again.
constant int EFFECT_STEPS = 28;
constant float EFFECT_THICK = 1.1;      // metres
static float effect_scenery(float3 p, float3 to, float away, float jitter, const device float *smooth, constant ShadowParams &s, constant EffectLights &e) {
    // Clear of the surface itself and of the light, whose own place may lie in what burns.
    float start = 0.25, end = away - 0.35;
    if (end <= start) return 1.0;
    float hidden = 0.0;
    for (int i = 0; i < EFFECT_STEPS && hidden < 1.0; i++) {
        float t = mix(start, end, (float(i) + jitter) / float(EFFECT_STEPS));
        float3 q = (p + to * t) * float3(e.metres);
        float2 g = game_of(q, s);
        if (any(g < 0.0) || g.x >= GAME_W || g.y >= 480.0) break;      // out of the picture nothing is known
        uint2 at = game_pixel(g);
        float z = smooth[at.y * GAME_COLS + at.x];
        if (z >= 1.0) continue;
        float behind = (-q.z - (z - s.offset) / s.slope) / e.metres[2];
        hidden = max(hidden, smoothstep(0.22, 0.42, behind) * (1.0 - smoothstep(EFFECT_THICK, 1.5 * EFFECT_THICK, behind)));
    }
    return 1.0 - hidden;
}

// The light on what is seen at every `scale`th pixel each way, and that pixel's depth, for `fragment_effect_upscale`.
fragment float4 fragment_effect_lights(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], depthcube_array<float> cubes [[texture(1)]],
                                       texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]],
                                       const device float *scenery [[buffer(0)]], constant ShadowParams &s [[buffer(1)]], constant float4 *feet [[buffer(2)]],
                                       constant Fit &f [[buffer(3)]], const device float *smooth [[buffer(4)]], constant float &scale [[buffer(5)]],
                                       constant Plane &plane [[buffer(6)]], constant EffectLights &e [[buffer(7)]]) {
    float2 pixel = min(floor(in.position.xy) * scale + floor(scale * 0.5), float2(depth.get_width() - 1, depth.get_height() - 1));
    float d = depth.read(uint2(pixel));
    float2 g = game_position(pixel + 0.5, f);
    bool body = d < 1.0 && before_scenery(g, d, scenery, fine, low, plane, s.fine_scenery != 0);
    float3 p = camera_point(g, body ? d / 0.998 : scenery_depth(g, s, feet, smooth), s) / float3(e.metres);
    float3 dx = dfdx(p), dy = dfdy(p), n = cross(dx, dy);
    if (d >= 1.0) return float4(0.0, 0.0, 0.0, d);
    if (dot(n, p) > 0.0) n = -n;
    // Over an outline the slope is of no surface.
    bool edge = max(length(dx), length(dy)) > 0.15;
    n = edge ? float3(0.0) : normalize(n + 1e-9);
    // The steps start unlike from pixel to pixel, or they would show as bands.
    float jitter = fract(52.9829189 * fract(dot(floor(in.position.xy), float2(0.06711056, 0.00583715))));
    float3 sum = float3(0.0);
    for (int i = 0; i < int(e.count); i++) {
        float3 way = p - e.place[i].xyz;
        float away = length(way), share = away * e.place[i].w;
        if (share >= 1.0) continue;
        float3 to = -way / max(away, 1e-3);
        // A body by its slopes, wrapped around it a little; the painted scenery, whose depths come in steps, as level ground.
        float faces = body ? (edge ? 0.5 : saturate((dot(n, to) + 0.25) / 1.25)) : 0.4 + 0.6 * saturate(dot(float3(e.up), to));
        float ends = 1.0 - share * share;
        float light = faces * ends * ends / (0.6 + 0.4 * away * away);
        int cube = int(e.colour[i].w);
        if (light > 0.002 && cube >= 0) light *= mix(1.0, effect_shadow(cubes, uint(cube), way + n * (body ? 0.04 : 0.0), e), e.shows[cube]);
        if (light > 0.002 && cube >= 0) light *= mix(1.0, effect_scenery(p, to, away, jitter, smooth, s, e), e.shows[cube]);
        sum += light * e.colour[i].rgb;
    }
    return float4(sum * e.strength, d);
}

// The same at every pixel: of the four around it those on its surface (`fragment_light_upscale`).
fragment float4 fragment_effect_upscale(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], texture2d<float> low [[texture(1)]],
                                        constant float &scale [[buffer(0)]]) {
    float d = depth.read(uint2(in.position.xy));
    float2 t = (in.position.xy - floor(scale * 0.5) - 0.5) / scale, from = floor(t), w = t - from;
    int2 last = int2(low.get_width() - 1, low.get_height() - 1);
    float3 sum = 0.0, nearest = 0.0;
    float weight = 0.0, least = 1e9;
    for (int k = 0; k < 4; k++) {
        int2 c = int2(k & 1, k >> 1);
        float4 v = low.read(uint2(clamp(int2(from) + c, int2(0), last)));
        float gap = abs(v.a - d), b = (c.x == 0 ? 1.0 - w.x : w.x) * (c.y == 0 ? 1.0 - w.y : w.y);
        if (gap < 0.002) { sum += b * v.rgb; weight += b; }
        if (gap < least) { least = gap; nearest = v.rgb; }
    }
    return float4(weight > 0.0 ? sum / weight : nearest, 1.0);
}

// Over the twin, in linear light: more of the colours that are there, with a soft shoulder. The dark takes a little
// of the light's own.
fragment float4 fragment_apply_effect_lights(Plain in [[stage_in]], float4 behind [[color(0)]], texture2d<float> light [[texture(0)]]) {
    float3 l = light.read(uint2(in.position.xy)).rgb;
    if (all(l < 1e-3)) discard_fragment();
    float3 base = pow(behind.rgb, 2.2);
    l /= 1.0 + 0.12 * max3(l.r, l.g, l.b);
    float3 more = (base + 0.006) * l * 4.5;
    return float4(pow(base + more * (1.0 - base) / (1.0 + more), 1.0 / 2.2), behind.a);
}
