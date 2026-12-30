
// --- The ground mist (render/mist.rs; Runtime/Mist.md) ---
// `view`: the camera's whole-pixel position and the frame's middle; `map`: the map's size, the
// zoom's pull and the kind of ground (0 none); `ground`: z0, height, focal, rise and `pitch`: its
// sine and cosine (all as `location_place` takes them), then 1 / the pattern's unit and the side of
// a cell of `glow` in map pixels. `drift`: how far the two layers of wisps have gone (x) and
// changed (y), in periods of the pattern; `warp`: the same for what bends them, and the way they
// go over the ground. `body`: the strength, how high the mist stands (the height where a third is
// left), how far over the ground it counts as on it, and `--ground-mist-debug`. `flow`: the
// fluid (render/mist/flow.rs; `flow`'s corner in map pixels and 1 / its size there; z 0: at rest). `tone`: the
// night's own light on it (linear) and how much of the painted light it takes. `more`: the lights'
// count, how far the fluid has carried the wisps for a texel of 1 (map pixels), how much the mist hides
// of what lies in it, and how near two depths are one surface. The lights (render/lights.rs):
// place and height, 1 / their reach squared; colour (linear). `standing`: how many characters'
// `feet` follow: where on screen (game pixels), how much deeper the scenery under them is than
// the character there, and the scenery's depth there; its y: 1 where the shadow pass ran (`shadows`, `sp`);
// its z: how much churning a texel of 1 of `flow` stands for; its w: how much the patterns are
// stretched away from a low camera (mist.rs, `stretch`). `lift`: how far the
// lumps have gone along and across the drift and up, in their pattern's periods, and how many of
// those lie in the pattern's unit. `lee`: the side of a cell of `held` (how the drift goes around the scenery) in map pixels, and how many
// map pixels further along its drift the mist is where a texel of it is 1; then where what bends the
// wisps is looked up a second time. `swell`: how far the waves of height have run along the drift
// and slid across it, in their periods, and how much larger this picture shows its characters than
// a walking map does, and how far under the ground there is still mist, in its measures of height.
#define MIST_LIGHTS 8
#define MIST_FEET 16
// The mist's highest crests, in its measures of height (`body.y`), and the steps through it.
#define MIST_TOP 4.0
#define MIST_STEPS 10
// How far over its crests the steps start: mist the fluid has piled up or churned up rises there.
#define MIST_RISE 1.5
// How much higher churned mist stands, and how much more lumpy it is, for each unit of churning.
#define MIST_CHURN_UP 0.4
#define MIST_CHURN_LUMPS 0.7
// The swell: how many waves lie along the pattern's unit (mist.rs, `SWELL`), and how much lower a
// trough and higher a crest stand than the mist at rest.
#define MIST_SWELLS 3.6
#define MIST_SWELL float2(0.62, 1.42)
// Who stands in the mist is in the swell's way: how far behind them the mist lies calmer (a walking
// map's pixels over the ground), how wide at their feet and how much wider for each pixel behind,
// how much of the swell is left there, how much lower the mist lies there, and how much higher
// before them, where it piles up.
// How far from a character's feet its pixels in the mist lie at most (a walking map's game pixels):
// moved onto its ground in full within the first, not at all beyond the second.
#define MIST_LEGS float2(40.0, 70.0)
// How far from its feet a character's pixels still stand on the feet's floor (the same pixels):
// more than the tallest is high.
#define MIST_TALL 200.0
#define MIST_LEE 70.0
#define MIST_LEE_WIDE float2(9.0, 0.16)
#define MIST_LEE_SWELL 0.25
#define MIST_LEE_LOW 0.22
#define MIST_BOW 0.3
// The mist's height where it is thinnest, as a share of the crests'; how much the lumps add to it
// and take from it. In a character's or an object's shadow the mist keeps 1 - the shadow pass's
// strength (render/shadows/map.rs) to these powers of the moon's and the lamps' light and of the sky's.
#define MIST_LOW 0.14
#define MIST_EAT 1.3
#define MIST_SHADE 2.47
#define MIST_SHADE_SKY 1.47
// How much of the shadows the mist keeps under a full cloud. More than the ground does (`SHADOW_KEPT`):
// its moonlight has the cloud taken off already, and it lies over the ground's shadow and would hide it.
#define MIST_SHADE_KEPT 0.75
struct Mist {
    float4 view; float4 map; float4 ground; float4 pitch; float4 drift; float4 warp; float4 body; float4 flow; float4 tone; float4 more;
    float4 light_at[MIST_LIGHTS]; float4 light_colour[MIST_LIGHTS];
    float4 standing; float4 feet[MIST_FEET]; float4 lift; float4 lee; float4 swell;
};

// How much mist there is at a place: `s` over the ground (the pattern's units, along and across
// the drift) and `h` its height, 0 on the ground to 1 at the highest crest. A body that stands
// `MIST_LOW` high where it is thinnest and 1 on a wisp's crest, dense at its foot and thinning
// evenly to its top; the lumps' pattern adds to it and takes from it, the more the higher up, so
// its top is ragged and it has lumps and hollows inside.
// `wisps`: the pattern's plain noise in a small picture of its own (clouds.rs, `wisps`). These look-ups
// lie several texels apart from one pixel to the next, so the picture must fit the GPU's cache: the
// clouds' own is eight times as large.
static float mist_crest(float2 s, constant Mist &m, texture2d<float> wisps) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    float wisp = smoothstep(0.28, 0.68, 0.64 * wisps.sample(repeated, s * float2(1.3, 3.2) + m.drift.xy).r
                                        + 0.36 * wisps.sample(repeated, s * float2(3.0, 7.0) + m.drift.zw).r);
    return MIST_LOW + (1.0 - MIST_LOW) * wisp;
}
// `pile`: how much mist the fluid has left here (1 at rest), `churn`: how much it is churned up,
// `wave`: how high the swell stands here (1 at rest).
static float mist_density(float2 s, float h, float pile, float churn, float wave, constant Mist &m, texture2d<float> wisps, texture3d<float> detail) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    // Where the fluid has taken mist away it stands lower, where it has piled or churned it up
    // higher; and it rises and sinks with the swell.
    float crest = min(mist_crest(s, m, wisps) * wave * clamp(pile * pile, 0.05, 1.6) * (1.0 + MIST_CHURN_UP * churn), MIST_RISE);
    float body = (crest - h) / (0.8 * crest);
    float eat = MIST_EAT * (1.0 + MIST_CHURN_LUMPS * churn);
    if (body <= -0.5 * eat) return 0.0;
    // The lumps ride the swell up and down.
    float lump = detail.sample(repeated, float3(s * m.lift.w + m.lift.xy, 1.7 * h / wave - m.lift.z)).r;
    return saturate(body + eat * mix(0.4, 1.0, saturate(h / crest)) * (lump - 0.5));
}

// The swell at a place of the pattern: waves of height that run through the mist ahead of its
// drift, their fronts across it. 0 in a trough, 1 on a crest.
static float mist_swell(float2 s, constant Mist &m, texture2d<float> wisps) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    return smoothstep(0.3, 0.7, wisps.sample(repeated, s * float2(MIST_SWELLS, 1.1) + m.swell.xy).r);
}

// The map point of the ground under `place` (`Ground::below`).
static float2 mist_below(float2 place, constant Mist &m) {
    if (m.map.w == 2.0) return float2(place.x, -place.y * m.pitch.x);
    float r = place.y / m.ground.y;
    float y = (m.pitch.y - r * m.pitch.x) / max(r * m.pitch.y + m.pitch.x, 1e-3);
    return float2(place.x * (m.pitch.x + y * m.pitch.y) / m.ground.y, y) * m.ground.z + 0.5 * m.map.xy;
}

// The fluid at a map point of the ground: how far the mist there was carried (map pixels over the
// ground: across, and toward the camera), how much of it is left (1 at rest), how much it is churned up.
static float4 mist_fluid(float2 below, constant Mist &m, texture2d<float> flow) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    float4 t = flow.sample(near_edge, (below - m.flow.xy) * m.flow.zw);
    return float4((t.xy - 0.5) * 2.0 * m.more.y, t.z * 2.5, t.w * m.standing.z);
}

// The low mist's pixels lie fixed on the map, not on the screen: `scale` twin pixels a side, moved
// back by `off` of them, and `cell` of them away from the map's first (`Renderer::mist_pass`). As
// the camera goes, a place keeps its pixel and its step's offset: on the screen's own grid the
// mist at every edge of the scenery changed with each pixel the camera went, and flickered.
// `floors`: 1 where the map has floors of its own (`fragment_mist_low`).
struct MistGrid { float scale; float fine; float2 off; float2 cell; float floors; float unused; };

// --- The light in the mist, in space ---
// A grid fitted to what the camera sees: columns of `first.z` game pixels a side, each with its levels
// by height over the ground up to `first.w`. Its columns lie fixed on the map (`first.xy`: the game
// position of the first one's corner), so the light doesn't swim as the camera goes. `size`: the
// grid's cells.
struct MistVolume { float4 first; float4 size; };
// The way to the light over the ground, how far aside it goes for each unit of height (lower than the
// moon stands: a long way through the mist gives its banks shadows to be seen by), and how fast the
// mist on that way takes the light.
#define MIST_MOON normalize(float2(0.6, 0.45))
#define MIST_LEAN 2.4
#define MIST_TAKES 0.8
#define MIST_LIGHT_STEPS 5
// The light from all around, which no cloud and no bank keeps off: its share of the painted light, its
// colour (cool, as the night's sky, of a brightness of about 1) and how much is left of it at the ground.
#define MIST_SKY 0.20
#define MIST_SKY_COLOUR float3(0.76, 1.04, 1.24)
#define MIST_SKY_LOW 0.45
// How fast the mist goes over to the colour of the shaded ground below it as a cloud takes the light
// (at `cloud-shadow-strength` 1 wholly under a full one).
#define MIST_MUTED 1.1
// All of it but the light of attacks and fire: how bright the mist is on the whole.
#define MIST_LEVEL 0.58
// How much brighter it is than that where neither a cloud's nor a caster's shadow falls on it.
#define MIST_CLEAR 0.35
// The moon's colour on the mist (paler than the sky's), and how much of its light the mist gives.
#define MIST_MOON_COLOUR float3(0.88, 1.02, 1.12)
#define MIST_MOON_GAIN 0.9
// The same for the painted lamps' light, and how much paler than the ground's it is on the mist: of the
// ground's own colour and brightness its banks could not be told from the floor of a room.
#define MIST_LAMP_GAIN 1.6
#define MIST_LAMP_PALE 0.25
// How much of the ground's own hue the moon's and the sky's light on the mist takes: in their cool colours
// alone it lay over warm ground as a grey film.
#define MIST_TINT 0.7

// Where the point at height `z` on the way from the camera to game position `g` stands over the
// ground (as `ray_place`).
static float2 mist_place(float2 g, float z, constant Mist &m) {
    float2 at = m.view.xy + g + (g - m.view.zw) * m.map.z;
    if (m.map.w == 2.0) return float2(at.x, -(at.y + z * m.pitch.y) / m.pitch.x);
    float2 p = (at - 0.5 * m.map.xy) / m.ground.z;
    float away = (m.ground.y - z) / max(m.pitch.x + p.y * m.pitch.y, 1e-3);
    return float2(p.x * away, away * (m.pitch.y - p.y * m.pitch.x));
}

// How much mist there is at a place and a height, for the light on its way through it (as `mist_at`
// has it, less what who stands in it does to the swell).
static float mist_there(float2 place, float z, constant Mist &m, texture2d<float> wisps, texture3d<float> detail,
                        texture2d<float> flow, texture2d<float> held) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    float2 below = mist_below(place, m);
    float4 fluid = m.flow.z > 0.0 ? mist_fluid(below, m, flow) : float4(0.0, 0.0, 1.0, 0.0);
    float2 along = normalize(m.warp.zw * float2(1.0, m.standing.w)), across = float2(-along.y, along.x);
    float2 q = place * m.pitch.z * float2(1.0, m.standing.w) - float2(fluid.x, -fluid.y * m.standing.w) / 640.0;
    float2 s = float2(dot(q, along), dot(q, across));
    float ahead = held.sample(near_edge, below / (m.lee.x * float2(held.get_width(), held.get_height()))).r * m.lee.y / 640.0;
    s += float2(ahead, 0.0) + 0.30 * (float2(wisps.sample(repeated, s * float2(0.45, 0.8) + m.warp.xy).r,
                                             wisps.sample(repeated, s.yx * float2(0.7, 0.4) + m.lee.zw).r) - 0.5);
    float wave = mix(MIST_SWELL.x, MIST_SWELL.y, mist_swell(s, m, wisps));
    return m.body.x * min(fluid.z, 1.6) * mist_density(s, z / (MIST_TOP * m.body.y), fluid.z, fluid.w, wave, m, wisps, detail);
}

// Where on screen (a game position) a place over the ground at height `z` is seen: `mist_place` the other way.
static float2 mist_seen(float2 place, float z, constant Mist &m) {
    float2 at;
    if (m.map.w == 2.0) {
        at = float2(place.x, -place.y * m.pitch.x - z * m.pitch.y);
    } else {
        float over = m.ground.y - z, away = max(over * m.pitch.x + place.y * m.pitch.y, 1e-3);
        at = float2(place.x, over * m.pitch.y - place.y * m.pitch.x) / away * m.ground.z + 0.5 * m.map.xy;
    }
    return (at - m.view.xy + m.view.zw * m.map.z) / (1.0 + m.map.z);
}

// How much mist there is in each cell of the grid, a column at a time: the light goes through these
// (`mist_light`), many cells through the same ones.
kernel void mist_fill(texture3d<float, access::write> out [[texture(0)]], texture2d<float> wisps [[texture(1)]],
                      texture2d<float> flow [[texture(3)]], texture3d<float> detail [[texture(4)]], texture2d<float> held [[texture(6)]],
                      constant Mist &m [[buffer(0)]], constant MistVolume &v [[buffer(1)]], uint2 id [[thread_position_in_grid]]) {
    float2 g = v.first.xy + (float2(id) + 0.5) * v.first.z;
    for (uint level = 0; level < uint(v.size.z); level++) {
        float z = (float(level) + 0.5) / v.size.z * v.first.w;
        out.write(float4(mist_there(mist_place(g, z, m), z, m, wisps, detail, flow, held)), uint3(id, level));
    }
}

// The light in each cell of the grid: the moon's (what the clouds over that very height and the mist
// on the way to it leave), the painted lamps', the sky's from all around, and that of attacks and
// fire. Its w: how much of it the casters leave. A column at a time, with what is the same all up it
// worked out once. `dense`: how much mist each cell has (`mist_fill`).
// The shadow pass's "not through floors" (`past_ledge`) for the mist over a walking map, by the ground it lies on
// (Z `z0`, the line there off by `bent`): or it held the shadows of who stands on a platform above, which the
// ground doesn't show.
static float mist_past_ledge(float shadowed, float2 uv, float2 g, float z0, float bent, constant Mist &m, constant MistGrid &grid,
                             constant ShadowParams &sp, constant float4 *casters, texture2d<ushort> owners, texture2d<float> floors) {
    uint whose = shadow_of(owners, uv, sp);
    float3 p = camera_point(g, (z0 - sp.offset - bent) / sp.slope, sp);
    if (whose == 0 || under_bridge(p, sp)) return shadowed;
    float4 ground = casters[sp.feet + whose - 1];
    float h = dot(ground.xyz, p) + ground.w;
    if (h >= -BELOW) return shadowed;
    // Unless the floors go down to it in a slope.
    float kept = grid.floors != 0.0 ? shadowed : 0.0, last = 0.0;
    float2 from = casters[whose - 1].xy + 0.5;
    for (int i = 1; i <= 8 && kept > 0.0; i++) {
        float2 gs = mix(from, g, float(i) / 8.0);
        float z = floors.read(uint2(clamp(m.view.xy + gs + (gs - m.view.zw) * m.map.z, float2(0.0), m.map.xy - 1.0))).r;
        float seen = dot(ground.xyz, camera_point(gs, (z - sp.offset - bent) / sp.slope, sp)) + ground.w;
        if (last - seen > -0.5 * h) kept = 0.0;
        last = seen;
    }
    return mix(kept, shadowed, max(casters[whose - 1].z, 1.0 - smoothstep(BELOW, LOWER, -h)));
}
// Whether a depth at game position `g` is a shadow caster's: a character's or what it holds, by the facing buffer
// (render/shadows/map.rs), a game pixel around, too, as a silhouette may miss it.
static bool of_caster(float2 g, float d, texture2d<float> facing) {
    float2 scale = float2(facing.get_width(), facing.get_height()) / float2(GAME_W, 480.0);
    const float2 around[5] = { float2(0.0), float2(1.0, 0.0), float2(-1.0, 0.0), float2(0.0, 1.0), float2(0.0, -1.0) };
    for (int i = 0; i < 5; i++) {
        float z = facing.read(uint2(clamp((g + around[i]) * scale, float2(0.0), float2(facing.get_width(), facing.get_height()) - 1.0))).y;
        if (z > 0.0 && abs(z - d / 0.998) < 0.01 * z) return true;
    }
    return false;
}
kernel void mist_light(texture3d<float, access::write> out [[texture(0)]], texture2d<float> wisps [[texture(1)]],
                       texture2d<float> glow [[texture(2)]], texture2d<float> flow [[texture(3)]], texture3d<float> detail [[texture(4)]],
                       depth2d<float> shadows [[texture(5)]], texture2d<float> held [[texture(6)]], texture2d<float> floors [[texture(7)]],
                       texture2d<float> sky [[texture(8)]], texture3d<float> dense [[texture(9)]],
                       texture2d<float> pattern [[texture(10)]], texture2d<ushort> owners [[texture(11)]],
                       constant Mist &m [[buffer(0)]], constant MistVolume &v [[buffer(1)]],
                       constant MistGrid &grid [[buffer(2)]], constant float4 *casters [[buffer(3)]], constant ShadowParams &sp [[buffer(4)]], constant Clouds &clouds [[buffer(5)]],
                       uint2 id [[thread_position_in_grid]]) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    constexpr sampler reached(coord::normalized, filter::linear, address::clamp_to_edge, compare_func::less_equal);
    float2 g = v.first.xy + (float2(id) + 0.5) * v.first.z;
    float top = v.first.w;
    float2 aside = MIST_MOON * MIST_LEAN;
    float long_way = length(float3(aside, 1.0)) / m.body.y;
    // Where the column stands to the shadow pass: the ground's depth, and its line bent to the casters' feet.
    float z0 = m.ground.x, bent = 0.0;
    if (m.standing.y != 0.0) {
        if (grid.floors != 0.0 && m.map.w == 2.0) z0 = floors.read(uint2(clamp(m.view.xy + g + (g - m.view.zw) * m.map.z, float2(0.0), m.map.xy - 1.0))).r;
        float weights = 0.0;
        for (int i = 0; i < int(m.standing.x); i++) {
            float2 to = m.feet[i].xy - (g - 0.5);
            float w = 1.0 / (dot(to, to) + 1.0);
            float stands = (m.feet[i].w - m.feet[i].z) / 0.998, own = m.feet[i].w - sp.slope * stands - sp.offset;
            float3 up = camera_point(g, (z0 - sp.offset - own) / sp.slope, sp) - camera_point(m.feet[i].xy + 0.5, stands, sp);
            bent += w * own * bends(dot(sp.up.xyz, up) * sp.beside.w, sp);
            weights += w;
        }
        if (weights > 0.0) bent /= weights;
    }
    float y = m.view.y + g.y + (g.y - m.view.w) * m.map.z;
    float across_y = m.pitch.x + (y - 0.5 * m.map.y) / m.ground.z * m.pitch.y;
    for (uint level = 0; level < uint(v.size.z); level++) {
        float z = (float(level) + 0.5) / v.size.z * top;
        float2 place = mist_place(g, z, m), below = mist_below(place, m);
        // Toward the light, in longer and longer steps up to the mist's top: how much mist is on the way.
        float passed = 0.0, was = 0.0;
        for (int i = 1; i <= MIST_LIGHT_STEPS; i++) {
            float k = float(i) / float(MIST_LIGHT_STEPS), now = k * k * (top - z), middle = 0.5 * (was + now);
            float2 over_place = place + aside * middle;
            float2 column = (mist_seen(over_place, z + middle, m) - v.first.xy) / (v.first.z * v.size.xy);
            // The grid ends with the screen: beyond it the mist itself.
            bool inside = all(column > 0.0) && all(column < 1.0);
            passed += (now - was) * long_way * (inside ? dense.sample(near_edge, float3(column, (z + middle) / top)).r
                                                       : mist_there(over_place, z + middle, m, wisps, detail, flow, held));
            was = now;
        }
        float through = exp(-MIST_TAKES * passed);
        float open = 1.0;
        float2 shade = 1.0;
        if (m.standing.y != 0.0) {
            shade = pow(1.0 - sp.strength, float2(MIST_SHADE, MIST_SHADE_SKY));
            float seen = m.map.w == 2.0 ? z0 - z * m.pitch.y / m.ground.w : m.ground.x + (m.ground.y - z) / max(across_y, 1e-3);
            float4 clip = light_clip(sp, camera_point(g, (seen - sp.offset - bent) / sp.slope, sp));
            float2 uv = map_uv(clip);
            if (clip.w > 0.0 && all(uv > 0.0) && all(uv < 1.0)) open = shadows.sample_compare(reached, uv, min(clip.z - 6.0 * sp.bias, 1.0));
            if (open < 1.0 && m.map.w == 2.0) open = 1.0 - mist_past_ledge(1.0 - open, uv, g, z0, bent, m, grid, sp, casters, owners, floors);
        }
        float4 cell = glow.sample(near_edge, below / (m.pitch.w * float2(glow.get_width(), glow.get_height())));
        float3 painted = m.tone.w * cell.rgb * cell.rgb;
        float bright = dot(painted, float3(0.2126, 0.7152, 0.0722));
        // The clouds stand in the moon's way only; what the sky gives is muted under them below.
        float share = 0.0, cloud = 0.0, dimmed = 1.0;
        if (clouds.kind != 0.0) {
            share = cloud_share(below, clouds, sky).x;
            cloud = cloud_cover(place, z, clouds, pattern, CLOUD_EDGE);
            if (clouds.debug == 1.0) dimmed = pow(share, 2.2);
            else if (clouds.debug == 2.0 || clouds.debug == 4.0) dimmed = pow(1.0 - 0.8 * cloud, 2.2);
        }
        // The ground's hue, of a brightness of 1, where enough is painted to tell it; never bluer than the moon's.
        float3 hue = painted / max(bright, 1e-4);
        hue.b = min(hue.b, MIST_MOON_COLOUR.b);
        float tint = MIST_TINT * smoothstep(0.002, 0.02, bright);
        float3 moon = share * bright * MIST_MOON_GAIN * mix(MIST_MOON_COLOUR, hue, tint) * (1.0 - clouds.strength * cloud);
        float3 lamps = (1.0 - share) * MIST_LAMP_GAIN * mix(painted, float3(bright), MIST_LAMP_PALE);
        float3 around = (m.tone.rgb + MIST_SKY * mix(painted, bright * mix(MIST_SKY_COLOUR, hue, tint), 0.5 + 0.45 * share)) * mix(MIST_SKY_LOW, 1.0, saturate(z / (0.6 * top)));
        float taken = clouds.strength * cloud * share;
        shade = mix(shade, 1.0, (1.0 - MIST_SHADE_KEPT) * taken);
        float3 c = (moon + lamps) * through * mix(shade.x, 1.0, open) + around * mix(shade.y, 1.0, open);
        float muted = saturate(MIST_MUTED * taken);
        c *= MIST_LEVEL * dimmed * (1.0 + MIST_CLEAR * open * (1.0 - muted));
        // Under a cloud the mist goes over to the colour of the shaded ground below it: its waves are seen by
        // how much they differ from that, and only the moon's light is to give it form.
        float3 ground = cell.rgb * cell.rgb * (1.0 - taken) * mix(shade.y, 1.0, open);
        c = mix(c, ground, muted);
        float3 here = float3(place, z);
        for (int i = 0; i < int(m.more.x); i++) {
            float3 to = m.light_at[i].xyz - here;
            float far = 1.0 + dot(to, to) * m.light_at[i].w;
            c += m.light_colour[i].rgb / (far * far);
        }
        out.write(float4(c, open), uint3(id, level));
    }
}

// The mist over what a twin pixel shows, at depth `d`: its colour times how much of it there is,
// and how much it hides (premultiplied, for the twin's gamma-encoded colours). The mist lies on
// the ground and thins out upward, so a pixel has as much of it as the mist above its place: all
// on the ground, little at a character's knees. Wisps: two layers of the pattern stretched along
// the drift, each going at its own pace and bent by a third, so they change shape on their way.
// `z0`: the depth of the ground it lies on there.
static float4 mist_at(float2 pixel, float d, float start, float z0, constant Mist &m, constant Fit &f,
                      texture2d<float> wisps, texture2d<float> glow, texture2d<float> flow,
                      texture3d<float> detail, texture2d<float> held, constant MistVolume &v, texture3d<float> lights) {
    if (m.map.w == 0.0 || d >= 1.0) return float4(0.0);
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    float2 g = game_position(pixel, f);
    float2 at, below, place; float up;
    location_place(g, d, m.view.xy, m.view.zw, m.map.xy, m.map.z, m.map.w, z0, m.ground.y, m.ground.z,
                   m.pitch.x, m.pitch.y, m.ground.w, at, below, place, up);
    // None beyond the map: the camera goes below its last rows, where the panel lies.
    if (any(at < 0.0) || any(at > m.map.xy)) return float4(0.0);
    // Nothing above the mist (most of a wall, a character from the knees up).
    if (up - m.body.z >= MIST_TOP * MIST_RISE * m.body.y && m.body.w != 1.0) return float4(0.0);
    // The fluid under this pixel; each step below takes its own, of the place it passes over.
    bool flows = m.flow.z > 0.0;
    float4 wake = flows ? mist_fluid(below, m, flow) : float4(0.0, 0.0, 1.0, 0.0);
    // The fluid alone: carried to the right redder, down the picture greener, less mist darker,
    // churned up paler.
    if (m.body.w == 4.0) return float4(mix(float3(0.5 + 0.5 * wake.xy / m.more.y, 0.0) * (0.25 + 0.5 * wake.z), float3(1.0), 0.5 * saturate(wake.w)), 1.0);
    // The painted light around, and how much is painted there at all.
    float4 painted = glow.sample(near_edge, below / (m.pitch.w * float2(glow.get_width(), glow.get_height())));
    // None far under the ground (an opening in a wall, a pit), nor on the black around the scenery.
    float gate = smoothstep(-m.swell.w, -0.5 * m.swell.w, up / m.body.y) * smoothstep(0.25, 0.75, painted.a);
    // Thinner where the painting is dark: there the pale mist shows at once, and as dense as on
    // lit ground, where it must be dense to be seen at all, it would take the place over.
    gate *= mix(0.55, 1.0, smoothstep(0.02, 0.16, dot(painted.rgb * painted.rgb, float3(0.2126, 0.7152, 0.0722))));
    if (m.body.w == 1.0) {
        // Heights: under the ground blue, in the mist's reach green to yellow, above it red.
        float k = up / m.body.y;
        return float4(k < -0.5 ? float3(0.1, 0.2, 0.9) : (k < MIST_TOP ? float3(saturate(k / MIST_TOP), 0.8, 0.1) : float3(0.8, 0.15, 0.1)), 0.7);
    }
    // Its light, by its place in the grid (`mist_light`).
    float2 column = (g - v.first.xy) / (v.first.z * v.size.xy);
    if (m.body.w == 3.0) return float4(pow(1.0 - exp(-lights.sample(near_edge, float3(column, saturate(up / v.first.w))).rgb), float3(1.0 / 2.2)), 1.0);
    // The way to the camera from here, over the ground for each unit of height: a walking map is seen
    // from one side everywhere, a battle's picture from its camera's place.
    float2 lean = m.map.w == 2.0 ? float2(0.0, -m.pitch.y / m.pitch.x) : -place / max(m.ground.y - up, 1e-4);
    float2 carried = float2(wake.x, -wake.y * m.standing.w) / 640.0;
    // From a low camera the patterns are stretched away from it, and the way they go with them.
    float2 scale = m.pitch.z * float2(1.0, m.standing.w);
    float2 along = normalize(m.warp.zw * float2(1.0, m.standing.w)), across = float2(-along.y, along.x);
    // What bends the wisps, once: it changes little over the few steps.
    float2 q = place * scale - carried;
    float2 s0 = float2(dot(q, along), dot(q, across));
    // The drift goes around the scenery: the mist here is this much further along than over open
    // ground (held up before a wall, sped on past its corners), so the wisps are looked up there.
    float ahead = held.sample(near_edge, below / (m.lee.x * float2(held.get_width(), held.get_height()))).r * m.lee.y / 640.0;
    // The drift around the scenery alone: held up bluer, sped on redder.
    if (m.body.w == 6.0) return float4(saturate(0.5 + 8.0 * ahead * 640.0 / m.lee.y), 0.3, saturate(0.5 - 8.0 * ahead * 640.0 / m.lee.y), 1.0);
    float2 bend = float2(ahead, 0.0) + 0.30 * (float2(wisps.sample(repeated, s0 * float2(0.45, 0.8) + m.warp.xy).r,
                                 wisps.sample(repeated, s0.yx * float2(0.7, 0.4) + m.lee.zw).r) - 0.5);
    // Who stands in the mist blocks the swell a little: behind them, down the drift, the mist lies
    // calmer and lower, and before them it piles up.
    float calm = 0.0, bow = 0.0;
    float2 down_drift = float2(m.warp.z, -m.warp.w);
    for (int i = 0; i < int(m.standing.x); i++) {
        float2 foot = m.view.xy + m.feet[i].xy + (m.feet[i].xy - m.view.zw) * m.map.z;
        float2 to = (below - foot) * float2(1.0, 1.0 / max(m.pitch.x, 0.3)) / m.swell.z;
        float behind = dot(to, down_drift), beside = to.x * down_drift.y - to.y * down_drift.x;
        float wide = MIST_LEE_WIDE.x + MIST_LEE_WIDE.y * max(behind, 0.0);
        calm = max(calm, smoothstep(0.0, 8.0, behind) * exp(-behind / MIST_LEE) * exp(-beside * beside / (wide * wide)));
        float2 before = to + 9.0 * down_drift;
        bow = max(bow, exp(-dot(before, before) / 100.0));
    }
    float stands = 1.0 + MIST_BOW * bow * (1.0 - calm) - MIST_LEE_LOW * calm;
    // The swell on the ground here and over the place the way to the camera passes at the mist's
    // top: each step takes its own between the two.
    float2 top_place = (place + lean * (MIST_RISE * MIST_TOP * m.body.y - up)) * scale - carried;
    float2 swells = float2(mist_swell(s0 + bend, m, wisps), mist_swell(float2(dot(top_place, along), dot(top_place, across)) + bend, m, wisps));
    // Through the mist from its highest crest down to what is seen, a few steps along the way to
    // the camera, each with the mist of the place the way passes over at that height. Each pixel
    // starts `start` of a step off (16 offsets over 4 x 4 pixels, evened out by `fragment_mist_even`),
    // so the steps don't show as layers. Front to back: what is nearer hides what is behind. Each
    // step takes the light of its own height from the grid.
    float crests = MIST_TOP * m.body.y, top = MIST_RISE * crests, from = max(up - m.body.z, 0.0);
    float stride = (top - from) / float(MIST_STEPS);
    float left = 1.0, darkest = 1.0;
    float3 scattered = float3(0.0);
    for (int i = 0; i < MIST_STEPS; i++) {
        float z = top - (float(i) + start) * stride;
        float2 over_place = place + lean * (z - up);
        // The fluid of the place this step is over: a trodden path is a cut through the mist, seen
        // from the side, with its near bank before it.
        float4 fluid = flows ? mist_fluid(mist_below(over_place, m), m, flow) : wake;
        float2 p = over_place * scale - float2(fluid.x, -fluid.y * m.standing.w) / 640.0;
        float2 s = float2(dot(p, along), dot(p, across)) + bend;
        float swell = mix(swells.x, swells.y, saturate((z - up) / max(top - up, 1e-4)));
        float wave = stands * mix(1.0, mix(MIST_SWELL.x, MIST_SWELL.y, swell), mix(1.0, MIST_LEE_SWELL, calm));
        float thick = m.body.x * gate * min(fluid.z, 1.6) * mist_density(s, z / crests, fluid.z, fluid.w, wave, m, wisps, detail) * stride / m.body.y;
        if (thick <= 0.0) continue;
        float a = 1.0 - exp(-thick);
        float4 there = lights.sample(near_edge, float3(column, z / v.first.w));
        scattered += left * a * there.rgb;
        darkest = min(darkest, there.a);
        left *= 1.0 - a;
    }
    float a = 1.0 - left;
    if (m.body.w == 2.0) return float4(float3(a), 1.0);
    // The casters' shadows in the mist: black where one falls on any step.
    if (m.body.w == 5.0) return float4(float3(darkest), 1.0);
    if (a <= 0.0) return float4(0.0);
    return float4(pow(1.0 - exp(-scattered / a), float3(1.0 / 2.2)) * a, a * m.more.z);
}

// Whether a pixel lies well above the mist (`mist_at` gives none there): asked before its depth is
// evened out.
static bool mist_above(float2 pixel, float d, float z0, constant Mist &m, constant Fit &f) {
    float2 at, below, place; float up;
    location_place(game_position(pixel, f), d, m.view.xy, m.view.zw, m.map.xy, m.map.z, m.map.w, z0, m.ground.y, m.ground.z,
                   m.pitch.x, m.pitch.y, m.ground.w, at, below, place, up);
    return up - m.body.z > 1.3 * MIST_TOP * MIST_RISE * m.body.y && m.body.w != 1.0;
}

// The mist at every Nth twin pixel (texel i: twin pixel N i + N / 2), with that pixel's depth for
// `fragment_mist_upscale`. The depth is evened out over the surface around it: the scenery's
// depths come in steps, which would show as steps in the mist's height.
struct MistLow { float4 mist [[color(0)]]; float depth [[color(1)]]; };
fragment MistLow fragment_mist_low(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]],
                                   texture2d<float> wisps [[texture(1)]], texture2d<float> glow [[texture(2)]],
                                   texture2d<float> flow [[texture(3)]], constant Mist &m [[buffer(0)]],
                                   constant Fit &f [[buffer(1)]], constant MistGrid &grid [[buffer(2)]],
                                   const device float *scenery [[buffer(3)]], texture3d<float> detail [[texture(4)]],
                                   texture3d<float> lights [[texture(5)]], constant MistVolume &volume [[buffer(4)]],
                                   texture2d<float> held [[texture(6)]], texture2d<float> floors [[texture(7)]],
                                   texture2d<float> facing [[texture(8)]]) {
    float scale = grid.scale;
    float2 pixel = clamp(floor(in.position.xy) * scale + floor(scale * 0.5) - grid.off, float2(0.0), f.size - 1.0);
    float d = depth.read(uint2(pixel));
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
    // A walking map's ground is the floor under what the pixel shows (ground.rs, `Floors`): the
    // map's level ground lies at several depths.
    bool storeys = grid.floors != 0.0 && m.map.w == 2.0;
    float z0 = m.ground.x;
    if (storeys) z0 = floors.read(uint2(clamp(m.view.xy + g + (g - m.view.zw) * m.map.z, float2(0.0), m.map.xy - 1.0))).r;
    // Nearer than the scenery a row up and down too: where the ground goes from one of the depths' steps
    // to the next, the twin's finer edge lies a little off the game's, and rows of ground a step nearer
    // than the scenery's own depth there were moved as a character, which striped the mist.
    float behind = scenery[gp.y * GAME_COLS + gp.x];
    for (int i = -1; i <= 1; i += 2) {
        float z = scenery[uint(clamp(int(gp.y) + i, 0, 479)) * GAME_COLS + gp.x];
        if (z >= 0.0) behind = min(behind, z);
    }
    // What else stands before the scenery (a chest) stays on its own floor: by the characters' its mist jumped as they
    // walked past.
    if (m.standing.x > 0.0 && d < behind - 0.0005 && (m.standing.y == 0.0 || of_caster(g, d, facing))) {
        float all = 0.0, nearest = 1e9;
        float2 whose = float2(0.0);
        for (int i = 0; i < int(m.standing.x); i++) {
            float2 to = m.feet[i].xy - (g - 0.5);
            float w = 1.0 / (dot(to, to) * dot(to, to) + 1.0);
            stand += w * m.feet[i].z;
            all += w;
            if (dot(to, to) < nearest) whose = m.feet[i].xy;
            nearest = min(nearest, dot(to, to));
        }
        // A character stands on its feet's floor, whatever it is seen before: its head before a
        // gallery is not on the gallery.
        if (storeys && sqrt(nearest) < MIST_TALL * m.swell.z) {
            z0 = floors.read(uint2(clamp(m.view.xy + whose + (whose - m.view.zw) * m.map.z, float2(0.0), m.map.xy - 1.0))).r;
        }
        // Only near the feet.
        stand *= (1.0 - smoothstep(MIST_LEGS.x, MIST_LEGS.y, sqrt(nearest) / m.swell.z)) / all;
    }
    if (mist_above(pixel + 0.5, d + stand, z0, m, f)) return o;
    // Mostly up and down the picture, as the steps run across it: up to 5 game pixels, the nearer
    // the more, each only if it is within a step or two of this depth.
    float2 per = f.size / float2(GAME_W, 480.0);
    const float3 around[6] = { float3(0.9, 1.6, 1.0), float3(-0.9, -1.6, 1.0), float3(-0.9, 3.2, 0.65), float3(0.9, -3.2, 0.65),
                               float3(0.0, 4.9, 0.3), float3(0.0, -4.9, 0.3) };
    float sum = d, count = 1.0;
    for (int i = 0; i < 6; i++) {
        float t = depth.read(uint2(clamp(pixel + around[i].xy * per, float2(0.0), f.size - 1.0)));
        if (abs(t - d) < m.more.w * (1.0 + 0.35 * abs(around[i].y))) { sum += around[i].z * t; count += around[i].z; }
    }
    // An ordered pattern of 16 offsets over 4 x 4 of these pixels.
    const float order[16] = { 0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0 };
    uint2 cell = uint2(int2(in.position.xy) + int2(grid.cell)) & 3;
    float start = (order[cell.y * 4 + cell.x] + 0.5) / 16.0;
    o.mist = mist_at(pixel + 0.5, sum / count + stand, start, z0, m, f, wisps, glow, flow, detail, held, volume, lights);
    return o;
}

// Whether two depths `gap` apart lie on one surface: wholly within `near` (a little over a step
// of the scenery's depths, so a slope's steps are one surface), not at all from twice that. Eased
// between: a hard limit cut the mist along every step of a slope, into terraces with ragged rims.
static float mist_joined(float gap, float near) {
    return 1.0 - smoothstep(near, 2.0 * near, gap);
}
static float mist_near(constant Mist &m) {
    return max(m.more.w, 0.0015);
}

// The low mist evened out over 4 x 4 of its pixels, which hold all 16 of the steps' offsets: each
// pixel the mean of those around it on its surface (`mist_joined`), weighted 1, 2, 2, 2, 1 across
// and down, which counts every offset alike. And whether an edge is near (`edge`): mist around,
// and not all of it on this pixel's surface. Only there `fragment_mist_upscale` has work to do.
struct MistEven { float4 mist [[color(0)]]; float edge [[color(1)]]; };
fragment MistEven fragment_mist_even(Plain in [[stage_in]], texture2d<float> low [[texture(0)]], texture2d<float> low_depth [[texture(1)]],
                                     constant Mist &m [[buffer(0)]]) {
    int2 here = int2(in.position.xy), last = int2(low.get_width() - 1, low.get_height() - 1);
    float d = low_depth.read(uint2(here)).r, near = mist_near(m);
    const float tent[5] = { 1.0, 2.0, 2.0, 2.0, 1.0 };
    float4 sum = float4(0.0);
    float weight = 0.0, apart = 0.0;
    bool any_mist = false;
    for (int j = -2; j <= 2; j++)
        for (int i = -2; i <= 2; i++) {
            uint2 p = uint2(clamp(here + int2(i, j), int2(0), last));
            float gap = abs(low_depth.read(p).r - d);
            float4 v = low.read(p);
            float w = tent[i + 2] * tent[j + 2] * mist_joined(gap, near);
            sum += w * v;
            weight += w;
            apart = max(apart, gap);
            any_mist = any_mist || any(v != 0.0);
        }
    MistEven o;
    o.mist = sum / weight;
    o.edge = any_mist && apart >= near ? 1.0 : 0.0;
    return o;
}

// The low mist scaled up to every twin pixel, only from the low texels on the pixel's surface, so
// a leg's mist doesn't bleed onto the ground behind it.
// Where the scenery's depths end (a pipe before the ground behind it) the mist would end with
// them, from one twin pixel to the next. So near an edge (`edges`) a pixel of the scenery takes
// the mist of both sides' surfaces, as it is here, by the edge's soft form the depths' upscaling
// keeps (`recut_depths`; `fine`, `fine_edges`, placed as `plane` drew them, where `grid.fine` says
// so): the mist meets what stands in it in a smooth ramp along the painted edge. Without those
// (the game's own depths in the depth twin, one per game pixel) it takes the mist of each of the
// 3 x 3 game pixels' surfaces around it, by how near each lies (a quadratic B-spline): a ramp
// along the game's pixels. A character's own pixels keep their depth: its edge is as fine as the
// twin.
fragment float4 fragment_mist_upscale(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]],
                                      texture2d<float> low [[texture(1)]], texture2d<float> low_depth [[texture(2)]],
                                      texture2d<float> edges [[texture(3)]], texture2d<float> fine [[texture(4)]],
                                      texture2d<float> fine_edges [[texture(5)]], texture2d<float> map_depths [[texture(6)]],
                                      constant MistGrid &grid [[buffer(0)]], constant Mist &m [[buffer(1)]],
                                      constant Fit &f [[buffer(2)]], const device float *scenery [[buffer(3)]],
                                      constant Plane &plane [[buffer(4)]]) {
    constexpr sampler linear(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 size = float2(low.get_width(), low.get_height());
    float scale = grid.scale;
    float2 t = (in.position.xy - floor(scale * 0.5) - 0.5 + grid.off) / scale;
    float4 c;
    if (edges.sample(linear, (t + 0.5) / size).r == 0.0) {
        c = low.sample(linear, (t + 0.5) / size);
    } else {
        float d = depth.read(uint2(in.position.xy)), near = mist_near(m);
        float2 i0 = floor(t), w = t - i0;
        float2 g = game_position(in.position.xy, f);
        int2 gp = int2(game_pixel(g));
        float own = scenery[gp.y * GAME_COLS + gp.x];
        float surface[9], share[9];
        int surfaces = 0;
        float2 at = map_point(plane, g);
        if (grid.fine != 0.0 && all(g >= plane.clip_from) && all(g < plane.clip_to) && on_map(plane, at)
            && abs(own - map_depths.read(uint2(clamp(map_point(plane, float2(gp) + 0.5), 0.0, plane.map_size - 1.0))).r) < 1e-6) {
            // The depth twin's scenery here is the upscaled map's (no background sprite over it).
            uint2 q = min(uint2(max(at, 0.0) * float2(fine.get_width(), fine.get_height()) / plane.map_size), uint2(fine.get_width() - 1, fine.get_height() - 1));
            float here = fine.read(q).r;
            float2 edge = fine_edges.read(q).rg;
            surfaces = 1;
            share[0] = 1.0;
            if (d < here - 0.0002) {
                // A character's pixel.
                surface[0] = d;
            } else {
                surface[0] = here;
                if (edge.g != 0.0) {
                    share[0] = here < edge.g ? edge.r : 1.0 - edge.r;
                    surface[1] = edge.g;
                    share[1] = 1.0 - share[0];
                    surfaces = 2;
                }
            }
        } else {
            // The surfaces around and each one's share; those within a third of a step are one
            // (mostly one or two are left).
            float2 off = g - (float2(gp) + 0.5);
            float3 bx = float3(0.5 * (0.5 - off.x) * (0.5 - off.x), 0.75 - off.x * off.x, 0.5 * (0.5 + off.x) * (0.5 + off.x));
            float3 by = float3(0.5 * (0.5 - off.y) * (0.5 - off.y), 0.75 - off.y * off.y, 0.5 * (0.5 + off.y) * (0.5 + off.y));
            for (int k = 0; k < 9; k++) {
                int2 n = clamp(gp + int2(k % 3 - 1, k / 3 - 1), int2(0), int2(GAME_LAST, 479));
                float z = scenery[n.y * GAME_COLS + n.x];
                if (z < 0.0) z = d;
                int same = 0;
                while (same < surfaces && abs(surface[same] - z) > 0.25 * near) same++;
                if (same < surfaces) share[same] += bx[k % 3] * by[k / 3];
                else { surface[surfaces] = z; share[surfaces] = bx[k % 3] * by[k / 3]; surfaces++; }
            }
            // A character's pixel: nearer than the scenery here.
            if (d < own - 0.0005) { surface[0] = d; share[0] = 1.0; surfaces = 1; }
        }
        // The four low texels around, as `gather` gives them: below left, below right, above right,
        // above left.
        int2 last = int2(size) - 1;
        const int2 corner[4] = { int2(0, 1), int2(1, 1), int2(1, 0), int2(0, 0) };
        float4 depths = low_depth.gather(linear, (i0 + 1.0) / size), reach;
        float4 value[4];
        for (int k = 0; k < 4; k++) {
            value[k] = low.read(uint2(clamp(int2(i0) + corner[k], int2(0), last)));
            reach[k] = (corner[k].x == 0 ? 1.0 - w.x : w.x) * (corner[k].y == 0 ? 1.0 - w.y : w.y);
        }
        c = float4(0.0);
        for (int j = 0; j < surfaces; j++) {
            float4 gaps = abs(depths - surface[j]);
            float4 b = reach * (1.0 - smoothstep(near, 2.0 * near, gaps));
            float weight = b.x + b.y + b.z + b.w;
            float4 found;
            if (weight > 1e-3) {
                found = (b.x * value[0] + b.y * value[1] + b.z * value[2] + b.w * value[3]) / weight;
            } else {
                // None of the four lies on it (a thin thing): of the 4 x 4 around, those that do,
                // else the one nearest in depth.
                float4 sum = float4(0.0);
                float nearest_gap = 1e9;
                weight = 0.0;
                found = float4(0.0);
                for (int k = 0; k < 16; k++) {
                    uint2 p = uint2(clamp(int2(i0) - 1 + int2(k % 4, k / 4), int2(0), last));
                    float gap = abs(low_depth.read(p).r - surface[j]);
                    float4 v = low.read(p);
                    float on = mist_joined(gap, near);
                    sum += on * v;
                    weight += on;
                    if (gap < nearest_gap) { nearest_gap = gap; found = v; }
                }
                if (weight > 1e-3) found = sum / weight;
            }
            c += share[j] * found;
        }
    }
    // A grain of under one of the picture's 256 levels keeps the mist's faint slopes from showing as bands.
    float grain = fract(52.9829189 * fract(dot(floor(in.position.xy), float2(0.06711056, 0.00583715)))) - 0.5;
    c.rgb = max(c.rgb + grain / 255.0 * saturate(c.a * 40.0), 0.0);
    return c;
}

// The mist over the twin, the first draw of its next pass after the light (`Renderer::apply_mist`):
// blended as premultiplied. The clouds' rays (`light`'s second value, where `rays` is not 0) are in
// the twin already but stand in the air over the mist: what it hides of them is added again.
fragment float4 fragment_apply_mist(Plain in [[stage_in]], texture2d<float> mist [[texture(0)]],
                                    texture2d<float> light [[texture(1)]], constant float &rays [[buffer(0)]]) {
    float4 c = mist.read(uint2(in.position.xy));
    if (rays != 0.0) c.rgb += RAY_COLOUR * light.read(uint2(in.position.xy)).y * c.a;
    return c;
}
