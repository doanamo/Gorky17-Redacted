
// --- The light of attacks and fire (render/effect_lights.rs, renderer/effect_lights.rs) ---

#define EFFECT_CUBES 2      // CUBES in effect_lights.rs
#define EFFECT_MOST 8       // MOST in lights.rs
// All in metres of the camera's space (`metres`: what one is along each of its axes).
struct EffectLights {
    packed_float3 metres; float count;
    packed_float3 up; float strength;
    float near; float far; float shows[EFFECT_CUBES];   // what the cubes see, and how much of each one's shadows shows
    float size[EFFECT_CUBES]; float unused[2];          // how large what glows is: its radius
    float4 place[EFFECT_MOST];                          // w: 1 / its reach
    float4 colour[EFFECT_MOST];                         // w: its cube, below 0 none
    float4 own[2 * EFFECT_MOST];                        // the body that takes none of it (`Body`), all 0 for none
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

// How much of a light reaches the place `way` from it past the bodies: as in the shadow maps (`scenery_shadow`), but around a
// light of radius `size`. First how far from the light what stands before it is (`EFFECT_SEARCHED`), then the share of the light
// over the area it covers there (`EFFECT_LOOKED_UP`): sharp where a body meets the ground, softer the further behind it.
constant int EFFECT_SEARCHED = 16;
constant int EFFECT_LOOKED_UP = 32;
constant float EFFECT_WIDEST = 0.3;     // metres
static float effect_shadow(depthcube_array<float> cubes, uint cube, float3 way, float2 turn, constant EffectLights &e) {
    constexpr sampler nearest(filter::nearest);
    constexpr sampler lit(filter::linear, compare_func::less_equal);
    float away = length(way), deep = e.far / (e.far - e.near), size = e.size[cube];
    float3 to = way / max(away, 1e-4);
    float3 aside = normalize(cross(to, abs(to.y) < 0.9 ? float3(0.0, 1.0, 0.0) : float3(1.0, 0.0, 0.0))), over = cross(to, aside);
    // At least a texel and a half of the cube.
    float least = 0.006 + 0.006 * away, widest = clamp(size * away / 0.4, least, EFFECT_WIDEST);
    float sum = 0.0, found = 0.0;
    for (int i = 0; i < EFFECT_SEARCHED; i++) {
        float2 o = on_disc(i, EFFECT_SEARCHED, turn) * widest;
        float3 at = way + aside * o.x + over * o.y, sides = abs(at);
        float ahead = max3(sides.x, sides.y, sides.z), seen = cubes.sample(nearest, at, cube);
        float before = seen < 1.0 ? e.near / max(1.0 - seen / deep, 1e-4) : e.far;
        if (before < ahead - 0.02) { sum += before / ahead; found += 1.0; }
    }
    if (found == 0.0) return 1.0;
    float share = max(sum / found, 0.05), wide = clamp(size * (1.0 - share) / share, least, widest);
    sum = 0.0;
    for (int i = 0; i < EFFECT_LOOKED_UP; i++) {
        float2 o = on_disc(i, EFFECT_LOOKED_UP, turn) * wide;
        float3 at = way + aside * o.x + over * o.y, sides = abs(at);
        float ahead = max(max3(sides.x, sides.y, sides.z) - 0.02, e.near);
        sum += cubes.sample_compare(lit, at, cube, deep * (1.0 - e.near / ahead));
    }
    return sum / float(EFFECT_LOOKED_UP);
}

// How much of a light reaches `p` past the painted scenery: steps along the way to it (`to`, `away` long), each
// looked up in the scenery's depths. What is seen there hides the light where the way runs behind it, but no deeper
// than such things are thick: only their fronts are known, and further behind the way is free again.
constant int EFFECT_STEPS = 28;
constant float EFFECT_THICK = 1.1;      // metres
constant float EFFECT_AROUND = 0.7;     // metres: how near a light is around a body rather than on one side of it
static float effect_scenery(float3 p, float3 to, float away, float jitter, const device float4 *smooth, constant ShadowParams &s, constant EffectLights &e) {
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
        float4 seen = smooth[at.y * GAME_COLS + at.x];
        if (seen.x >= 1.0) continue;
        float z = seen.x + dot(seen.yz, g - 0.5 - float2(at));
        float behind = (-q.z - (z - s.offset) / s.slope) / e.metres[2];
        hidden = max(hidden, smoothstep(0.22, 0.42, behind) * (1.0 - smoothstep(EFFECT_THICK, 1.5 * EFFECT_THICK, behind)));
    }
    return 1.0 - hidden;
}

// The smooth models of the frame once more, at the pixels the light is worked out at: which way their smoothed surfaces face, in the
// viewer's axes, 0 for one without normals.
fragment float4 fragment_effect_normals(Out in [[stage_in]]) { return float4(length_squared(in.normal) > 0.0 ? normalize(in.normal) : float3(0.0), 1.0); }

// Which way the body seen at `p` with depth `d` faces, in metres of the camera's space: that model's normal here, or at an outline of
// a pixel beside this one; 0 where no smooth model is seen (a weapon, a crate).
static float3 effect_normal(uint2 here, float d, float3 p, texture2d<float> normals, depth2d<float> depths, constant EffectLights &e) {
    float3 n = float3(0.0);
    float least = 0.2;      // metres
    int2 last = int2(normals.get_width() - 1, normals.get_height() - 1);
    for (int i = 0; i < 9; i++) {
        int k = (i + 4) % 9;        // its own first
        uint2 at = uint2(clamp(int2(here) + int2(k % 3 - 1, k / 3 - 1), int2(0), last));
        float gap = abs(depths.read(at) - d) / e.metres[2];
        if (gap >= least) continue;
        least = gap;
        n = normals.read(at).xyz;
        if (i == 0 && gap < 0.04) break;
    }
    if (all(n == 0.0)) return n;
    float3 toward = -normalize(p), right = normalize(float3(1.0, 0.0, 0.0) - toward * toward.x);
    return normalize(right * n.x + cross(toward, right) * n.y + toward * n.z);
}

// The light on what is seen at every `scale`th pixel each way, and that pixel's depth (below 0 a body's), for `fragment_effect_upscale`.
fragment float4 fragment_effect_lights(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], depthcube_array<float> cubes [[texture(1)]],
                                       texture2d<float> normals [[texture(2)]], depth2d<float> normal_depths [[texture(3)]],
                                       texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]],
                                       const device float *scenery [[buffer(0)]], constant ShadowParams &s [[buffer(1)]], constant float4 *feet [[buffer(2)]],
                                       constant Fit &f [[buffer(3)]], const device float4 *smooth [[buffer(4)]], constant float &scale [[buffer(5)]],
                                       constant Plane &plane [[buffer(6)]], constant EffectLights &e [[buffer(7)]]) {
    float2 pixel = min(floor(in.position.xy) * scale + floor(scale * 0.5), float2(depth.get_width() - 1, depth.get_height() - 1));
    float d = depth.read(uint2(pixel));
    float2 g = game_position(pixel + 0.5, f);
    bool body = d < 1.0 && before_scenery(g, d, scenery, fine, low, plane, s.fine_scenery != 0);
    float3 p = camera_point(g, body ? d / 0.998 : lit_ground(g, d, scenery, s, feet, smooth), s) / float3(e.metres);
    float3 dx = dfdx(p), dy = dfdy(p), n = cross(dx, dy);
    if (d >= 1.0) return float4(0.0, 0.0, 0.0, d);
    if (dot(n, p) > 0.0) n = -n;
    // Over an outline the slope is of no surface.
    bool edge = max(length(dx), length(dy)) > 0.15;
    n = edge ? float3(0.0) : normalize(n + 1e-9);
    // The depths of a smoothed body know only the flat faces it is made of, whose edges would cut its light.
    if (body) {
        float3 smooth_one = effect_normal(uint2(in.position.xy), d, p, normals, normal_depths, e);
        if (any(smooth_one != 0.0)) { n = smooth_one; edge = false; }
    }
    // The steps start unlike from pixel to pixel, or they would show as bands.
    float jitter = grain(in.position.xy);
    float2 turn = turned(in.position.xy);
    float3 sum = float3(0.0);
    for (int i = 0; i < int(e.count); i++) {
        float3 way = p - e.place[i].xyz;
        float away = length(way), share = away * e.place[i].w;
        if (share >= 1.0) continue;
        float3 to = -way / max(away, 1e-3);
        // A body by its slopes, wrapped around it a little; the painted scenery, whose depths come in steps, as level ground.
        float faces = body ? (edge ? 0.5 : saturate((dot(n, to) + 0.25) / 1.25)) : 0.4 + 0.6 * saturate(dot(float3(e.up), to));
        // Close by, what glows is no point but all around: the way to a burning body's middle turns about within a few pixels of its skin.
        if (body) faces = mix(0.5, faces, smoothstep(0.1, EFFECT_AROUND, away));
        float ends = 1.0 - share * share;
        float light = faces * ends * ends / (0.6 + 0.4 * away * away);
        int cube = int(e.colour[i].w);
        if (light > 0.002 && cube >= 0) light *= mix(1.0, effect_shadow(cubes, uint(cube), way + n * (body ? 0.04 : 0.0), turn, e), e.shows[cube]);
        if (light > 0.002 && cube >= 0) light *= mix(1.0, effect_scenery(p, to, away, jitter, smooth, s, e), e.shows[cube]);
        // The shocked body itself takes none of its light.
        float3 own = e.own[2 * i].xyz;
        if (body && own.x > 0.0) {
            float3 aside = float3(e.own[2 * i].w, e.own[2 * i + 1].xy);
            light *= smoothstep(1.0, 1.4, dot(own, way * way) + 2.0 * dot(aside, way.xxy * way.yzz));
        }
        sum += light * e.colour[i].rgb;
    }
    return float4(sum * e.strength, body ? -d : d);
}

// The same at every pixel: of the four around it those on its surface (`fragment_light_upscale`).
fragment float4 fragment_effect_upscale(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], texture2d<float> light [[texture(1)]],
                                        texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]],
                                        const device float *scenery [[buffer(0)]], constant ShadowParams &s [[buffer(1)]], constant Fit &f [[buffer(3)]],
                                        constant float &scale [[buffer(5)]], constant Plane &plane [[buffer(6)]]) {
    float d = depth.read(uint2(in.position.xy));
    bool body = d < 1.0 && before_scenery(game_position(in.position.xy, f), d, scenery, fine, low, plane, s.fine_scenery != 0);
    float2 t = (in.position.xy - floor(scale * 0.5) - 0.5) / scale, from = floor(t), w = t - from;
    int2 last = int2(light.get_width() - 1, light.get_height() - 1);
    float3 sum = 0.0, nearest = 0.0;
    float weight = 0.0, least = 1e9;
    for (int k = 0; k < 4; k++) {
        int2 c = int2(k & 1, k >> 1);
        float4 v = light.read(uint2(clamp(int2(from) + c, int2(0), last)));
        float gap = apart(abs(v.a), v.a < 0.0, d, body), b = (c.x == 0 ? 1.0 - w.x : w.x) * (c.y == 0 ? 1.0 - w.y : w.y);
        if (gap < 1.0) { sum += b * v.rgb; weight += b; }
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
