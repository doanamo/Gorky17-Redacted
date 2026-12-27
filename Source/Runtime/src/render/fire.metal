
// --- Volumetric fire (render/fire.rs, render/renderer/fire.rs; Runtime/Fire.md) ---
// A burning body's fire is a fluid in a box that stands in the world: the air's flow and pressure on
// a grid of FIRE_LOW cells, the hot gas on one twice as fine each way. All lengths below are the
// flow's cells unless said otherwise, all times seconds.
#define FIRE_LOW int3(48, 64, 48)

struct Fire {
    float4 step;        // the step, the cells in a metre, the time, how much fuel burns (0 to 1)
    float4 shift;       // how far the box has moved since the last step; w: where the noise starts
    float4 origin;      // the box's first corner in the world, in cells; w: 1 in a new fire
    float4 head;        // the middle of a person's head from there, in cells, and its radius; w 0: none
};

constexpr sampler fire_box(coord::normalized, filter::linear, address::clamp_to_zero);
constexpr sampler fire_tile(coord::normalized, filter::linear, address::repeat);

// How fast hot gas rises by itself (metres / s^2 at full heat), how much of its swirl a step gives
// back, how hard the air around it stirs it.
#define FIRE_RISE 9.0
#define FIRE_CURL 5.5
#define FIRE_STIR 7.0

static float3 fire_flow(texture3d<float> flow, float3 at) { return flow.sample(fire_box, at / float3(FIRE_LOW)).xyz; }

// A flow without sources or sinks: the curl of a smooth random field that repeats (`at` in its own
// texels, 32 a side).
static float3 fire_noise_flow(texture3d<float> noise, float3 at) {
    const float e = 0.75, s = 1.0 / 32.0;
    float3 x1 = noise.sample(fire_tile, (at + float3(e, 0, 0)) * s).xyz, x0 = noise.sample(fire_tile, (at - float3(e, 0, 0)) * s).xyz;
    float3 y1 = noise.sample(fire_tile, (at + float3(0, e, 0)) * s).xyz, y0 = noise.sample(fire_tile, (at - float3(0, e, 0)) * s).xyz;
    float3 z1 = noise.sample(fire_tile, (at + float3(0, 0, e)) * s).xyz, z0 = noise.sample(fire_tile, (at - float3(0, 0, e)) * s).xyz;
    return float3((y1.z - y0.z) - (z1.y - z0.y), (z1.x - z0.x) - (x1.z - x0.z), (x1.y - x0.y) - (y1.x - y0.x)) / (2.0 * e);
}

kernel void fire_clear(device atomic_uint *fuel [[buffer(0)]], uint id [[thread_position_in_grid]]) {
    atomic_store_explicit(&fuel[id], 0, memory_order_relaxed);
}

// The burning surface's points (in the fine grid's cells, w how strongly they burn) into the cells
// around each, as fuel (1024: a full cell).
kernel void fire_fuel(const device float4 *points [[buffer(0)]], device atomic_uint *fuel [[buffer(1)]], uint id [[thread_position_in_grid]]) {
    float4 p = points[id];
    int3 size = FIRE_LOW * 2, near = int3(floor(p.xyz));
    for (int z = -1; z <= 1; z++) for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        int3 c = near + int3(x, y, z);
        if (any(c < 0) || any(c >= size)) continue;
        float w = p.w * saturate(1.5 - length(float3(c) + 0.5 - p.xyz));
        if (w > 0.0) atomic_fetch_add_explicit(&fuel[(c.z * size.y + c.y) * size.x + c.x], uint(w * 700.0), memory_order_relaxed);
    }
}

kernel void fire_curl(texture3d<float> flow [[texture(0)]], texture3d<float, access::write> curl [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    int3 p = int3(id), last = FIRE_LOW - 1;
    float3 x1 = flow.read(uint3(min(p + int3(1, 0, 0), last))).xyz, x0 = flow.read(uint3(max(p - int3(1, 0, 0), 0))).xyz;
    float3 y1 = flow.read(uint3(min(p + int3(0, 1, 0), last))).xyz, y0 = flow.read(uint3(max(p - int3(0, 1, 0), 0))).xyz;
    float3 z1 = flow.read(uint3(min(p + int3(0, 0, 1), last))).xyz, z0 = flow.read(uint3(max(p - int3(0, 0, 1), 0))).xyz;
    float3 c = 0.5 * float3((y1.z - y0.z) - (z1.y - z0.y), (z1.x - z0.x) - (x1.z - x0.z), (x1.y - x0.y) - (y1.x - y0.x));
    curl.write(float4(c, length(c)), id);
}

// The flow carried along by itself, and what drives it: the hot gas rises, whirls keep turning, and
// the air is never quite still.
kernel void fire_move(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> curl [[texture(2)]],
                      texture3d<float> noise [[texture(3)]], texture3d<float, access::write> out [[texture(4)]],
                      constant Fire &f [[buffer(0)]], uint3 id [[thread_position_in_grid]]) {
    float dt = f.step.x, metre = f.step.y;
    float3 size = float3(FIRE_LOW), p = float3(id) + 0.5, q = p + f.shift.xyz;
    float3 v = fire_flow(flow, q - dt * fire_flow(flow, q - 0.5 * dt * fire_flow(flow, q)));
    float hot = heat.sample(fire_box, q / size).r;
    v.y += dt * FIRE_RISE * metre * hot;
    float3 e = float3(1.0, 0.0, 0.0);
    float3 toward = float3(curl.sample(fire_box, (q + e.xyy) / size).w - curl.sample(fire_box, (q - e.xyy) / size).w,
                           curl.sample(fire_box, (q + e.yxy) / size).w - curl.sample(fire_box, (q - e.yxy) / size).w,
                           curl.sample(fire_box, (q + e.yyx) / size).w - curl.sample(fire_box, (q - e.yyx) / size).w);
    float3 turning = curl.sample(fire_box, q / size).xyz;
    v += dt * FIRE_CURL * cross(toward / (length(toward) + 1e-3), turning);
    // Two sizes of stirring, fixed in the world and drifting up: by the heat, and a breath everywhere.
    float3 world = (p + f.origin.xyz) / metre;
    float3 stir = fire_noise_flow(noise, world * 11.0 - float3(0.0, 9.0 * f.step.z, 0.0) + f.shift.w)
                + 0.6 * fire_noise_flow(noise, world * 26.0 - float3(3.0 * f.step.z, 24.0 * f.step.z, 0.0) + f.shift.w);
    v += dt * metre * stir * FIRE_STIR * (0.05 + smoothstep(0.02, 0.5, hot));
    v *= exp(-dt * mix(2.2, 0.7, saturate(hot * 2.0)));
    // Calm at the box's sides, so nothing is thrown back from them.
    float3 side = min(p, size - p);
    v *= smoothstep(0.0, 4.0, min(side.x, side.z)) * smoothstep(0.0, 3.0, side.y);
    v = clamp(v, -8.0 * metre, 8.0 * metre);
    out.write(float4(f.origin.w > 0.0 ? float3(0.0) : v, 0.0), id);
}

// What flows out of each cell, less what burning gas swells by.
kernel void fire_spread(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        constant Fire &f [[buffer(0)]], uint3 id [[thread_position_in_grid]]) {
    int3 p = int3(id), last = FIRE_LOW - 1;
    float d = 0.5 * (flow.read(uint3(min(p + int3(1, 0, 0), last))).x - flow.read(uint3(max(p - int3(1, 0, 0), 0))).x
                   + flow.read(uint3(min(p + int3(0, 1, 0), last))).y - flow.read(uint3(max(p - int3(0, 1, 0), 0))).y
                   + flow.read(uint3(min(p + int3(0, 0, 1), last))).z - flow.read(uint3(max(p - int3(0, 0, 1), 0))).z);
    float2 hot = heat.sample(fire_box, (float3(id) + 0.5 + f.shift.xyz) / float3(FIRE_LOW)).rg;
    out.write(float4(d - 2.5 * smoothstep(0.5, 1.0, hot.r) * (1.0 - hot.g)), id);
}

kernel void fire_press(texture3d<float> pressure [[texture(0)]], texture3d<float> spread [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                       constant int4 &shift [[buffer(0)]], uint3 id [[thread_position_in_grid]]) {
    int3 p = int3(id) + shift.xyz;
    float sum = 0.0;
    const int3 around[6] = { int3(1, 0, 0), int3(-1, 0, 0), int3(0, 1, 0), int3(0, -1, 0), int3(0, 0, 1), int3(0, 0, -1) };
    for (int i = 0; i < 6; i++) {
        int3 n = p + around[i];
        // Open on all sides: no pressure outside, and none yet in a new fire (w 1).
        if (shift.w == 0 && all(n >= 0) && all(n < FIRE_LOW)) sum += pressure.read(uint3(n)).r;
    }
    out.write(float4((sum - spread.read(id).r) / 6.0), id);
}

kernel void fire_settle(texture3d<float> flow [[texture(0)]], texture3d<float> pressure [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        uint3 id [[thread_position_in_grid]]) {
    int3 p = int3(id), last = FIRE_LOW - 1;
    float3 push = 0.5 * float3(pressure.read(uint3(min(p + int3(1, 0, 0), last))).r - pressure.read(uint3(max(p - int3(1, 0, 0), 0))).r,
                               pressure.read(uint3(min(p + int3(0, 1, 0), last))).r - pressure.read(uint3(max(p - int3(0, 1, 0), 0))).r,
                               pressure.read(uint3(min(p + int3(0, 0, 1), last))).r - pressure.read(uint3(max(p - int3(0, 0, 1), 0))).r);
    out.write(float4(flow.read(id).xyz - push, 0.0), id);
}

// The flow at a fine cell, in fine cells a second, with whirls too small for the flow's grid where
// the gas is hot.
static float3 fire_fine_flow(texture3d<float> flow, texture3d<float> noise, constant Fire &f, float3 p, float hot) {
    float3 v = fire_flow(flow, 0.5 * p);
    float3 world = (0.5 * p + f.origin.xyz) / f.step.y;
    float3 fine = fire_noise_flow(noise, world * 58.0 - float3(0.0, 62.0 * f.step.z, 0.0) + f.shift.w);
    return 2.0 * (v + f.step.y * 0.42 * fine * smoothstep(0.03, 0.4, hot));
}

// The gas carried by the flow (its heat; its soot, 0 where it has just caught fire): first there...
kernel void fire_carry(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> noise [[texture(2)]],
                       texture3d<float, access::write> out [[texture(3)]], constant Fire &f [[buffer(0)]], uint3 id [[thread_position_in_grid]]) {
    float3 size = float3(FIRE_LOW * 2), p = float3(id) + 0.5, q = p + 2.0 * f.shift.xyz;
    float3 v = fire_fine_flow(flow, noise, f, p, heat.sample(fire_box, q / size).r);
    out.write(heat.sample(fire_box, (q - f.step.x * v) / size), id);
}

// ... then with half of what going there and back again loses given back (MacCormack), no further
// than the values it came from; burning, cooling and new fire.
kernel void fire_burn(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> noise [[texture(2)]],
                      texture3d<float> carried [[texture(3)]], texture3d<float, access::write> out [[texture(4)]],
                      constant Fire &f [[buffer(0)]], const device uint *fuel [[buffer(1)]], uint3 id [[thread_position_in_grid]]) {
    float dt = f.step.x;
    int3 whole = FIRE_LOW * 2;
    float3 size = float3(whole), p = float3(id) + 0.5, q = p + 2.0 * f.shift.xyz;
    float2 gas = carried.read(id).rg;
    float3 v = fire_fine_flow(flow, noise, f, p, heat.sample(fire_box, q / size).r);
    if (gas.r > 0.004) {
        float2 back = carried.sample(fire_box, (p + dt * v) / size).rg, was = heat.sample(fire_box, q / size).rg;
        int3 c = int3(floor(q - dt * v - 0.5));
        float2 least = float2(10.0), most = float2(0.0);
        for (int i = 0; i < 8; i++) {
            float2 s = heat.read(uint3(clamp(c + int3(i & 1, i >> 1 & 1, i >> 2), int3(0), whole - 1))).rg;
            least = min(least, s);
            most = max(most, s);
        }
        gas = clamp(gas + 0.5 * (was - back), least, most);
    }
    if (f.origin.w > 0.0) gas = float2(0.0);
    // It cools the faster the hotter it is (it glows), and where cold air is mixed in.
    // Flames die out before a person's face.
    float face = f.head.w > 0.0 ? 1.0 - smoothstep(0.8, 1.3, distance(0.5 * p, f.head.xyz) / f.head.w) : 0.0;
    gas.r = max(gas.r - dt * (1.9 + 2.4 * gas.r * gas.r) * (1.0 + 2.5 * face), 0.0);
    gas.g = gas.r > 0.0 ? saturate(gas.g + dt * 11.0 * (1.0 - gas.g)) : gas.g * exp(-dt * 2.5);
    // The fire on the surface: low all over, higher in patches that wander over it.
    float burning = saturate(float(fuel[(id.z * whole.y + id.y) * whole.x + id.x]) / 1024.0) * f.step.w;
    if (burning > 0.0) {
        float3 world = (0.5 * p + f.origin.xyz) / f.step.y;
        float slow = noise.sample(fire_tile, (world * 13.0 + float3(0.0, -2.2 * f.step.z, 0.7 * f.step.z) + f.shift.w) / 32.0).x;
        float quick = noise.sample(fire_tile, (world * 37.0 + float3(1.1 * f.step.z, -9.0 * f.step.z, 0.0) + f.shift.w) / 32.0).y;
        float patches = mix(0.42 + 0.3 * quick, 1.0, smoothstep(-0.12, 0.36, slow + 0.4 * quick));
        float lit = burning * patches;
        gas.g = mix(gas.g, 0.0, saturate(lit * 1.4));
        gas.r = max(gas.r, saturate(lit * 1.1));
    }
    out.write(float4(gas, 0.0, 0.0), id);
}

// The fire's light: the box in 2 x 3 x 2 parts, each a light at its middle (by how much burns where)
// as strong as what burns in it. xyz in cells, w the strength; eased, as the eye does not see single steps.
#define FIRE_LIGHTS 12
kernel void fire_light(texture3d<float> heat [[texture(0)]], device float4 *lights [[buffer(0)]], constant Fire &f [[buffer(1)]], uint id [[thread_position_in_grid]]) {
    int3 part = int3(id % 2, id / 2 % 3, id / 6), count = int3(12, 11, 12);
    float3 first = float3(part) * float3(FIRE_LOW) / float3(2, 3, 2), across = float3(FIRE_LOW) / float3(2, 3, 2) / float3(count);
    float4 sum = float4(0.0);
    for (int z = 0; z < count.z; z++) for (int y = 0; y < count.y; y++) for (int x = 0; x < count.x; x++) {
        float3 at = first + (float3(x, y, z) + 0.5) * across;
        float2 gas = heat.sample(fire_box, at / float3(FIRE_LOW)).rg;
        float w = gas.r * gas.r * gas.r * gas.g;
        sum += w * float4(at, 1.0);
    }
    float cell = across.x * across.y * across.z / (f.step.y * f.step.y * f.step.y);     // cubic metres
    float4 now = float4(sum.xyz / max(sum.w, 1e-4), sum.w * cell);
    float4 before = lights[id] - float4(f.shift.xyz, 0.0);
    float share = f.origin.w > 0.0 || before.w <= 1e-7 ? 1.0 : 1.0 - exp(-f.step.x / 0.035);
    lights[id] = now.w <= 1e-7 ? float4(before.xyz, before.w * (1.0 - share)) : mix(before, now, share);
}

// Where there is hot gas, in blocks of 2 cells a side and two cells around each: elsewhere a picture's
// way through the box goes in long strides and misses nothing.
kernel void fire_where(texture3d<float> heat [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    float most = 0.0;
    for (int i = 0; i < 216; i++) {
        float3 at = float3(id) * 2.0 - 1.5 + float3(i % 6, i / 6 % 6, i / 36);
        most = max(most, heat.sample(fire_box, at / float3(FIRE_LOW)).r);
    }
    out.write(float4(most > 0.012), id);
}

// Where the picture's pixels look into the box: the camera in the world, and a point `far` along the
// way through a point of the screen (x, y from -1 to 1): from + far * (right * x + up * y + ahead).
struct FireView {
    float4 from;        // in cells from the box's first corner; w the cells in a metre
    float4 right;       // w: the picture's first pixel (across)
    float4 up;          // w: the same (down)
    float4 ahead;       // w: how strong the fire's light on what is around it is
    float4 screen;      // the game's projection's size, a depth on screen for one of the camera's, the time
};

// What hot soot glows: a black body's red, green and blue (linear) at `heat` (0 to 1), 1 for the
// red of the hottest.
static float3 fire_glow(float heat) {
    float kelvin = mix(1150.0, 1960.0, heat);
    const float3 waves = float3(0.0235, 0.0262, 0.0310) * 1e6;         // 14388 / micrometres
    return exp(waves / 1960.0 * float3(1.0) - waves / kelvin) * float3(1.0, 0.29, 0.030);
}

static float fire_grain(float2 p) { return fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))); }

struct FirePicture { float4 fire [[color(0)]]; float4 light [[color(1)]]; };

// The fire as seen at a pixel (linear light, and in alpha what shows through it), and the light it
// throws on what is seen there.
fragment FirePicture fragment_fire(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]], texture3d<float> heat [[texture(1)]],
                                   texture3d<float> noise [[texture(2)]], texture2d<uint> bodies [[texture(3)]], texture3d<float> where [[texture(4)]],
                                   constant FireView &view [[buffer(0)]], constant Fit &fit [[buffer(1)]], constant Fire &f [[buffer(2)]],
                                   const device float4 *lights [[buffer(3)]]) {
    float2 pixel = in.position.xy + float2(view.right.w, view.up.w);
    float2 at = game_position(pixel, fit) - 0.5;            // Direct3D's pixel centres
    float2 screen = float2(2.0 * at.x / view.screen.x - 1.0, 1.0 - 2.0 * at.y / view.screen.y);
    float3 way = view.right.xyz * screen.x + view.up.xyz * screen.y + view.ahead.xyz;
    float seen = DEPTH_READ(uint2(pixel), 0) / view.screen.z, metre = view.from.w;
    float3 size = float3(FIRE_LOW);
    FirePicture o;

    // The light on what is seen here.
    float3 place = view.from.xyz + seen * way;
    float3 dx = dfdx(place), dy = dfdy(place);
    float3 facing = cross(dx, dy);
    if (dot(facing, way) > 0.0) facing = -facing;
    bool body = bodies.get_width() > 1 && bodies.read(uint2(pixel)).r != 0;
    bool edge = max(length(dx), length(dy)) > 0.12 * metre;
    float3 normal = edge ? float3(0.0) : normalize(facing + 1e-6);
    float lit = 0.0;
    if (seen < 0.999) {
        for (int i = 0; i < FIRE_LIGHTS; i++) {
            float3 to = (lights[i].xyz - place) / metre;
            float away = dot(to, to);
            float falls = body && !edge ? saturate((dot(normal, to) / sqrt(away + 1e-4) + 0.35) / 1.35) : 0.45;
            lit += lights[i].w * falls / (away + 0.035);
        }
    }
    lit *= view.ahead.w;
    lit /= 1.0 + 0.22 * lit;                                            // close to the fire no whiter than cloth in it
    o.light = float4(lit * float3(1.0, 0.40, 0.11), 1.0);

    // Through the box, as far as what is seen here.
    float3 a = -view.from.xyz / way, b = (size - view.from.xyz) / way;
    float3 low = min(a, b), high = max(a, b);
    float start = max(max(low.x, low.y), max(low.z, 0.0)), end = min(min(high.x, high.y), min(high.z, seen));
    o.fire = float4(0.0, 0.0, 0.0, 1.0);
    if (end <= start) return o;
    float along = length(way), stride = 0.22;                           // cells: a third of the finest wisps
    float t = start + stride / along * fire_grain(pixel + 17.0 * fract(view.screen.w * 7.13));
    float left = 1.0;
    float3 sum = float3(0.0);
    float3 rise = float3(0.0, view.screen.w, 0.0);
    for (int i = 0; i < 400 && t < end && left > 0.02; i++) {
        float3 p = view.from.xyz + t * way;
        if (where.read(min(uint3(max(p, 0.0)) / 2, uint3(FIRE_LOW / 2 - 1))).r == 0.0) {
            t += clamp((end - t) * along - 1.5, 0.15, 1.0) / along;
            continue;
        }
        // Shorter strides toward a surface, where the fire on it is thin; each seen at its middle.
        float now = min(clamp(0.3 * (end - t) * along, 0.07, stride), (end - t) * along), metres = now / metre;
        float middle = t + 0.5 * now / along;
        p = view.from.xyz + middle * way;
        t += now / along + 1e-6;
        // Finer than the grid: the gas folded and frayed by whirls that rise with it.
        float3 world = (p + f.origin.xyz) / metre;
        float3 fold = noise.sample(fire_tile, (world * float3(80.0, 48.0, 80.0) - rise * 72.0 + f.shift.w) / 32.0).xyz;
        float2 gas = heat.sample(fire_box, (p + 1.1 * fold) / size).rg;
        float fray = noise.sample(fire_tile, (world * float3(125.0, 60.0, 125.0) - rise * 105.0 + f.shift.w) / 32.0).x;
        float h = saturate(gas.r + 0.24 * fray * (1.0 - 0.6 * gas.r) * smoothstep(0.0, 0.12, gas.r));
        // The end of the way into a surface fades in, so nothing is cut off along a line.
        float soft = saturate((end - middle) * along / 1.2);
        float flame = smoothstep(0.10, 0.42, h) * soft;
        // Young flame is thin and clear; soot makes it glow. A trace of blue at its root.
        float3 glow = fire_glow(smoothstep(0.10, 0.82, h)) * flame * (0.05 + 0.95 * gas.g) * 54.0;
        glow += float3(0.05, 0.16, 0.5) * flame * (1.0 - gas.g) * 0.4;
        float dim = flame * gas.g * 8.0 + smoothstep(0.0, 0.10, h) * (1.0 - smoothstep(0.10, 0.3, h)) * gas.g * 1.1 * soft;
        sum += left * glow * metres;
        left *= exp(-dim * metres);
    }
    o.fire = float4(sum, left);
    return o;
}

// The fire over the twin (its next draw where the game drew the flame): added in linear light, with
// a soft shoulder, so its heart goes to yellow-white and never to a flat colour.
fragment float4 fragment_fire_over(Plain in [[stage_in]], float4 behind [[color(0)]], texture2d<float> fire [[texture(0)]],
                                   texture2d<float> light [[texture(1)]], constant float4 &first [[buffer(0)]]) {
    uint2 p = uint2(in.position.xy - first.xy);
    float4 f = fire.read(p);
    float3 base = pow(behind.rgb, 2.2), lit = light.read(p).rgb;
    // What is dark takes a little of the light too: black cloth is not black in it.
    base = base + (base + 0.006) * lit;
    float3 out = 1.0 - (1.0 - saturate(base * f.a)) * exp(-f.rgb);
    return float4(pow(out, 1.0 / 2.2), behind.a);
}
