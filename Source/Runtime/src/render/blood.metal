
// --- Blood (render/blood.rs, renderer/blood.rs; Runtime/Blood.md) ---

// How much of each colour a centimetre of blood takes, and what blood throws back where it is thick
// (linear light), fresh and dried.
constant float3 BLOOD_TAKES = float3(13.0, 42.0, 46.0);
constant float3 BLOOD_FRESH = float3(0.215, 0.0032, 0.0020), BLOOD_DRY = float3(0.070, 0.010, 0.007);

// The film on the ground. The camera as the battle's grid has it (metres; fire.metal, `FireView`): `from.w` a
// metre in the units of `location_place` (below 0: a camera without perspective), `across.w` and `up.w` the projection's size, `ahead.w` the
// time now. `ground`: its kind, z0, height, focal; `more`: the pitch's sine and cosine, rise, the film's side;
// `lies`: how far over or under its ground it still lies, the depth a cell of 1 stands for (mm), the heights a side.
struct BloodFilm { Plane plane; float4 from; float4 across; float4 up; float4 ahead; float4 ground; float4 more; float4 lies; };

// The cells blended smoothly (a cubic B-spline by four looks): straight blending showed them as diamonds.
static float2 blood_cells(texture2d<float> film, float2 at) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    float2 size = float2(film.get_width(), film.get_height());
    float2 p = at * size - 0.5, cell = floor(p), t = p - cell;
    float2 w0 = (1.0 - t) * (1.0 - t) * (1.0 - t) / 6.0, w1 = (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0;
    float2 w3 = t * t * t / 6.0, w2 = 1.0 - w0 - w1 - w3;
    float2 low = w0 + w1, high = w2 + w3;
    float2 a = (cell + 0.5 - 1.0 + w1 / low) / size, b = (cell + 0.5 + 1.0 + w3 / high) / size;
    return low.y * (low.x * film.sample(near_edge, a, level(0.0)).rg + high.x * film.sample(near_edge, float2(b.x, a.y), level(0.0)).rg)
         + high.y * (low.x * film.sample(near_edge, float2(a.x, b.y), level(0.0)).rg + high.x * film.sample(near_edge, b, level(0.0)).rg);
}

static float blood_shade(texture2d<float> map, float2 at, float2 size) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    return luminance(map.sample(near_edge, at / size, level(0.0)).rgb);
}

// The ground's height at a place (metres), straight between the tiles' corners.
static float blood_height(texture2d<float> heights, float2 place, float side, float corners) {
    float2 p = clamp(place / side, 0.0, 1.0) * (corners - 1.0), cell = min(floor(p), corners - 2.0), t = p - cell;
    uint2 c = uint2(cell);
    return mix(mix(heights.read(c).r, heights.read(c + uint2(1, 0)).r, t.x), mix(heights.read(c + uint2(0, 1)).r, heights.read(c + uint2(1, 1)).r, t.x), t.y);
}

fragment float4 fragment_blood_film(Plain in [[stage_in]], float4 behind [[color(0)]], constant BloodFilm &b [[buffer(1)]],
                                    texture2d<float> depths [[texture(0)]], texture2d<float> film [[texture(1)]],
                                    texture2d<float> heights [[texture(2)]], texture2d<float> map [[texture(3)]]) {
    constant Plane &p = b.plane;
    float2 game = in.position.xy * float2(GAME_W, 480.0) / p.size - p.shift;
    float2 seen = map_point(p, game);
    if (any(game < p.clip_from) || any(game >= p.clip_to) || any(seen < 0.0) || any(seen >= p.map_size)) return behind;
    // Where the way through this pixel meets the painted ground: on the grid's floor first, then at the ground's height there.
    float2 screen = float2(2.0 * (game.x - 0.5) / b.across.w - 1.0, 1.0 - 2.0 * (game.y - 0.5) / b.up.w);
    float3 aside = b.across.xyz * screen.x + b.up.xyz * screen.y;
    bool flat_view = b.from.w < 0.0;
    float3 from = flat_view ? b.from.xyz + aside : b.from.xyz, way = flat_view ? b.ahead.xyz : aside + b.ahead.xyz;
    if (way.z > -1e-6) return behind;
    float side = b.more.w, high = 0.0;
    float2 place = from.xy - way.xy * (from.z / way.z);
    for (int i = 0; i < 2; i++) {
        high = blood_height(heights, place, side, b.lies.w);
        place = from.xy + way.xy * ((high - from.z) / way.z);
    }
    float2 at = place / side;
    if (any(at <= 0.0) || any(at >= 1.0)) return behind;
    float2 cell = blood_cells(film, at);
    float deep = cell.x * b.lies.z;                                     // mm
    if (deep < 0.004) return behind;
    // Only where what is painted lies on that ground: not on a crate or a wall.
    float2 scale = float2(depths.get_width(), depths.get_height()) / p.map_size;
    float z = depths.read(min(uint2(seen * scale), uint2(depths.get_width() - 1, depths.get_height() - 1))).r;
    if (z >= 1.0) return behind;
    float2 on, below, there; float up;
    location_place(game, z, p.camera, p.centre, p.map_size, p.pull, b.ground.x, b.ground.y, b.ground.z, b.ground.w, b.more.x, b.more.y, b.more.z, on, below, there, up);
    float lies = 1.0 - smoothstep(b.lies.x, b.lies.y, abs(up - high * abs(b.from.w)));
    if (lies <= 0.0) return behind;

    // How long ago it was wetted: the thin dries first.
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    float age = max(b.ahead.w - film.sample(near_edge, at, level(0.0)).g * 65535.0, 0.0) * 0.25;
    float drying = 9.0 + 14.0 * min(deep, 2.5);
    float wet = 1.0 - smoothstep(0.35 * drying, 1.6 * drying, age), dry = 1.0 - wet;
    // Its surface's slope.
    float2 step = 0.8 / float2(film.get_width(), film.get_height());
    float2 slope = float2(blood_cells(film, at + float2(step.x, 0.0)).x - blood_cells(film, at - float2(step.x, 0.0)).x,
                          blood_cells(film, at + float2(0.0, step.y)).x - blood_cells(film, at - float2(0.0, step.y)).x) * b.lies.z / (2.0 * step * side * 1000.0);

    float3 base = pow(behind.rgb, 2.2);
    // The light on the ground here: the picture's around, as the ground's own colour is in it too.
    float3 light = float3(0.0);
    const float2 around[5] = { float2(0.0), float2(7.0, 2.0), float2(-6.0, 3.0), float2(2.0, -5.0), float2(-3.0, 6.0) };
    for (int i = 0; i < 5; i++) light += pow(map.sample(near_edge, (seen + around[i]) / p.map_size, level(0.0)).rgb, 2.2);
    float bright = luminance(light) / 5.0;
    // (Never less than some: in the dark a puddle was a black hole with a red rim.)
    float lit = 0.27 + 2.1 * mix(bright, luminance(base), 0.35);
    lit = lit / (1.0 + 0.7 * lit);
    // Where it is thin the ground shows through it; dried blood hides more, as it lies in the ground's grain.
    float cover = smoothstep(0.02, 0.22, deep);
    float3 through = exp(-BLOOD_TAKES * deep * 0.1 * mix(1.5, 2.3, dry));
    float3 own = mix(BLOOD_FRESH, BLOOD_DRY, dry) * lit;
    // Deep blood is darker: little of the light comes back.
    own *= mix(1.0, 0.62, smoothstep(0.4, 2.8, deep));
    float3 colour = base * through + own * (1.0 - through.g);
    // Wet blood shines, where its surface leans to throw the sky's light at the eye: at its rim, and
    // where it is thin over the ground's grain, whose slopes are taken from the picture's.
    float2 grain = float2(blood_shade(map, seen + float2(1.2, 0.0), p.map_size) - blood_shade(map, seen - float2(1.2, 0.0), p.map_size),
                          blood_shade(map, seen + float2(0.0, 1.2), p.map_size) - blood_shade(map, seen - float2(0.0, 1.2), p.map_size)) / (sqrt(bright) + 0.08);
    // The lamp stands behind and to the left as the picture has it, whichever way the grid lies: along `across` and `up` over the ground.
    float2 right = normalize(b.across.xy), away = normalize(b.ahead.xy);
    slope = -2.6 * slope + (right * -grain.x + away * grain.y) * 0.42 * (1.0 - 0.8 * smoothstep(0.8, 2.5, deep));
    float3 normal = normalize(float3(slope, 1.0)), eye = normalize(-way);
    float3 lamp = normalize(float3(-0.35 * right + 0.75 * away, 0.62));
    float facing = saturate(dot(normal, normalize(eye + lamp)));
    float glance = 0.03 + 0.97 * pow(1.0 - saturate(dot(normal, eye)), 5.0);
    float shine = 0.6 * pow(facing, 150.0) + 0.02 * pow(facing, 20.0);
    float wet_enough = wet * smoothstep(0.15, 0.7, deep);
    colour += wet_enough * (shine + 0.10 * glance) * (0.04 + bright) * float3(0.95, 0.98, 1.0);
    return float4(pow(mix(base, colour, cover * lies), 1.0 / 2.2), behind.a);
}

// The blood in flight. A particle (render/blood.rs, `Drawn`): twin pixels, its depth; `thick` in cm.
struct BloodDrop { packed_float2 at; float depth; float radius; packed_float2 along; float thick; float unused; };
// The picture it is summed up in: its first pixel in the twin and its size; how bright the ground is.
struct BloodSpray { float2 first; float2 size; float4 light; };
#define BLOOD_WIDE 2.2

struct BloodPoint {
    float4 position [[position]];
    float2 off;                 // from the middle of the particle's way, in its radii: along it and across
    float reach [[flat]];       // half the length of its way, in radii
    float thick [[flat]];
    float depth [[flat]];
};

vertex BloodPoint vertex_blood_drop(uint id [[vertex_id]], uint drop [[instance_id]], const device BloodDrop *drops [[buffer(0)]], constant BloodSpray &s [[buffer(1)]]) {
    const float2 corners[6] = { float2(-1, -1), float2(1, -1), float2(-1, 1), float2(1, -1), float2(1, 1), float2(-1, 1) };
    BloodDrop d = drops[drop];
    float2 along = float2(d.along);
    float far = length(along);
    float2 way = far > 1e-3 ? along / far : float2(1.0, 0.0);
    BloodPoint o;
    o.reach = far / d.radius;
    o.off = corners[id] * float2(o.reach + BLOOD_WIDE, BLOOD_WIDE);
    float2 at = float2(d.at) + along + (way * o.off.x + float2(-way.y, way.x) * o.off.y) * d.radius - s.first;
    o.position = float4(at / s.size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    // Drawn out along its way it is thinner, though not by all of that: it would fade.
    o.thick = d.thick / (1.0 + 0.45 * o.reach);
    o.depth = d.depth;
    return o;
}

fragment float2 fragment_blood_drop(BloodPoint in [[stage_in]], constant BloodSpray &s [[buffer(1)]], depth2d<float> depth [[texture(0)]]) {
    if (depth.read(uint2(in.position.xy + s.first)) < in.depth) discard_fragment();
    // Narrower toward its tail (`along` goes back the way it came), the more so the further it is drawn out: a drop, not a rod.
    float tail = saturate((in.off.x + in.reach) / max(2.0 * in.reach, 1e-3)) * saturate(in.reach);
    float2 off = float2(max(abs(in.off.x) - in.reach, 0.0), in.off.y) / (BLOOD_WIDE * (1.0 - 0.6 * tail));
    float near = saturate(1.0 - dot(off, off));
    float w = near * near * near;
    // How thick it is, and how much of a particle: the surface goes by the second, whatever the particle's size.
    return float2(2.0 * in.thick * w, w * saturate(in.thick / 0.25));
}

// The summed-up particles as one surface: where their sum passes a threshold there is liquid, its
// slopes from the thickness.
fragment float4 fragment_blood_spray(Plain in [[stage_in]], constant BloodSpray &s [[buffer(1)]], texture2d<float> sum [[texture(0)]]) {
    constexpr sampler near_edge(coord::pixel, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy - s.first;
    float2 here = sum.sample(near_edge, at).rg;
    float cover = smoothstep(0.10, 0.42, here.y);
    if (cover <= 0.0) discard_fragment();
    float dx = sum.sample(near_edge, at + float2(1.0, 0.0)).r - sum.sample(near_edge, at - float2(1.0, 0.0)).r;
    float dy = sum.sample(near_edge, at + float2(0.0, 1.0)).r - sum.sample(near_edge, at - float2(0.0, 1.0)).r;
    float3 normal = normalize(float3(-dx, -dy, 0.55));
    float3 lamp = normalize(float3(-0.45, -0.65, 0.62));
    // (Never less than most of a lit place's: in the dark it was lost against the ground.)
    float lit = 0.76 + 0.8 * sqrt(s.light.x), shone = 0.20 + 1.3 * sqrt(s.light.x);
    float turned = 0.45 + 0.55 * saturate(dot(normal, lamp));
    float opaque = 1.0 - exp(-here.r * 3.2);
    float3 colour = BLOOD_FRESH * mix(1.6, 0.8, smoothstep(0.4, 2.2, here.r)) * lit * turned;
    colour += pow(saturate(dot(normal, normalize(lamp + float3(0.0, 0.0, 1.0)))), 40.0) * 0.35 * shone;
    float a = cover * mix(0.45, 0.97, opaque);
    return float4(pow(colour, 1.0 / 2.2) * a, a);
}
