
// --- Volumetric fire (render/fire.rs, render/renderer/fire.rs; Runtime/Fire.md) ---
// A fire is a fluid in a box that stands in the world: the air's flow and pressure on a grid of
// FIRE_LOW cells, the hot gas on one twice as fine each way. All lengths below are the flow's cells
// unless said otherwise, all times seconds. There are nine kinds, each with pipelines of its own:
// - a burning body's, whose box is open on all sides and follows it;
// - the burning ground's (FIRE_GROUND): a floor that burns all over, in a box of FIRE_ACROSS tiles
//   each way that goes on at its other side. One stands for all the ground that burns, repeated over
//   it, and a map of the burning tiles cuts the flames out of it as they are drawn (`fire_map`);
// - a flame thrower's (FIRE_JET), in a box as a body's: puffs of fuel fly through it, push the air
//   along and burn on their way (`FireJet`);
// - the Medusa's plasma (FIRE_JET and FIRE_PLASMA): the same, but tight and without weight, and it only
//   glows: a white core with knots that stand in it, streaked along its way;
// - a burst's, where a Molotov breaks (FIRE_BURST), in a box that stands on the ground: gobs of fuel
//   fly out over the floor, take the air along and burn, and at first all hot gas swells;
// - an explosion's (FIRE_BURST and FIRE_SMOKE): the same with smoke, which stays as its flames cool;
// - what that leaves burning (FIRE_BURST and FIRE_REMAINS): the same with gobs that lie on the ground as
//   flat patches;
// - a rocket's trail (FIRE_BURST, FIRE_SMOKE and FIRE_TRAIL), in a long box along its way: gas shot from its nozzle burns
//   for a moment and leaves pale smoke;
// - a cloud of smoke (FIRE_BURST, FIRE_SMOKE and FIRE_COLD), of a grenade, a shot or the guided missile: its puffs give off
//   smoke and no heat.

constant int3 FIRE_LOW [[function_constant(0)]];
constant float FIRE_DETAIL [[function_constant(1)]];    // how fine the grid is next to the finest: the wisps finer than it go by the cells
constant int FIRE_LOOKS [[function_constant(2)]];       // fragment_fire
constant bool FIRE_GROUND [[function_constant(3)]];
constant bool FIRE_JET [[function_constant(4)]];
constant bool FIRE_BURST [[function_constant(5)]];
constant bool FIRE_SMOKE [[function_constant(6)]];       // an explosion: a burst whose gas leaves smoke (its third value)
constant bool FIRE_REMAINS [[function_constant(7)]];     // what an explosion leaves burning: a burst of patches that lie on the ground
constant bool FIRE_TRAIL [[function_constant(8)]];       // a rocket's trail: a burst with smoke, fed from the nozzle
constant bool FIRE_COLD [[function_constant(9)]];        // a cloud of smoke that never burned: a burst of it
constant bool FIRE_PLASMA [[function_constant(10)]];     // the Medusa's plasma: a flame thrower's jet that only glows
constant bool FIRE_BODY = !FIRE_GROUND && !FIRE_JET && !FIRE_BURST;
constant bool FIRE_FLOOR = FIRE_GROUND || FIRE_BURST;    // its box stands on the ground, which nothing flows through
constant bool FIRE_PUFFED = FIRE_JET || FIRE_BURST;      // fed by puffs that fly (`FireJet`)
#define FIRE_ACROSS 3
#define FIRE_FIELD 32       // the tiles a side of the ground's map (the battle's grid)

struct Fire {
    float4 step;        // the step, the cells in a metre, the time, how much fuel burns (0 to 1)
    float4 shift;       // how far the box has moved since the last step; w: where the noise starts
    float4 origin;      // the box's first corner in the world, in cells; w: 1 in a new fire
    float4 head;        // the middle of a person's head from there, in cells, and its radius; w 0: none. A flame thrower's: its muzzle.
                        // A burst's: its middle on the ground, w how much its gas still swells (0 to 1). A rocket's: its flame, w how strong its light is
    float4 colour;      // cold smoke's. A jet of plasma's: the way out of its mouth (a length of 1)
};

// The puffs of a flame thrower's flame (`FIRE_JET`), one after another from the muzzle on, or the
// gobs of a burst's fuel, each by itself.
#define FIRE_PUFFS 32
struct FirePuff {
    float4 at;          // its middle, w how wide it is by now
    float4 way;         // where it flies, a second; w the share of its life that is over, or how hard a gob burns
};
struct FireJet {
    float4 count;       // how many; how long they live, or the radius of a burst's pool and how much of it has dried up
    FirePuff puffs[FIRE_PUFFS];
};
// The flame at a place: how far from its middle line (1 at its side), and the puff there; far off
// where there is none.
struct FireStream { float off; float3 way; float age; float wide; float3 beside; };
static FireStream fire_stream(constant FireJet &jet, float3 p) {
    FireStream o = { 1e6, float3(0.0), 1.0, 1.0, float3(0.0) };
    for (int i = 0; i + 1 < int(jet.count.x); i++) {
        float4 a = jet.puffs[i].at, b = jet.puffs[i + 1].at;
        float3 to = b.xyz - a.xyz, from = p - a.xyz;
        float t = saturate(dot(from, to) / max(dot(to, to), 1e-6)), wide = mix(a.w, b.w, t);
        float off = length(from - t * to) / wide;
        if (off < o.off) o = { off, mix(jet.puffs[i].way.xyz, jet.puffs[i + 1].way.xyz, t), mix(jet.puffs[i].way.w, jet.puffs[i + 1].way.w, t), wide, from - t * to };
    }
    return o;
}

// A place in the noise that flies along with the fuel: when it left the muzzle, and where in the
// flame it is (`often`: texels in a metre).
static float3 fire_aboard(FireStream s, constant FireJet &jet, constant Fire &f, float often) {
    float left = f.step.z - s.age * jet.count.y;
    return (s.beside / f.step.y + left * length(s.way) / f.step.y * float3(0.48, 0.6, 0.64)) * often + f.shift.w;
}

// The gob of a burst's fuel that burns hardest at a place: how hard, where it flies, and where in it that is
// (in metres, for each gob elsewhere in the noise).
struct FireGob { float burns; float3 way; float3 within; };
static FireGob fire_gob(constant FireJet &jet, float3 p, float metre) {
    FireGob o = { 0.0, float3(0.0), float3(0.0) };
    for (int i = 0; i < int(jet.count.x); i++) {
        float4 at = jet.puffs[i].at, way = jet.puffs[i].way;
        float3 from = p - at.xyz;
        if (FIRE_REMAINS) from.y *= 1.7;                                // (flat on the ground)
        float wide = max(at.w, 1.0);                                    // (not lost between the cells)
        float burns = way.w * (1.0 - smoothstep(0.35, 1.0, length(from) / wide));
        if (burns > o.burns) o = { burns, way.xyz, from / metre + float(i) * float3(0.37, 0.71, 0.53) };
    }
    return o;
}

constexpr sampler fire_box(coord::normalized, filter::linear, address::clamp_to_zero);
constexpr sampler fire_tile(coord::normalized, filter::linear, address::repeat);

// How fast hot gas rises by itself (metres / s^2 at full heat), how much of its swirl a step gives
// back, how hard the air around it stirs it.
#define FIRE_RISE 9.0
#define FIRE_CURL 5.5
#define FIRE_TRAIL_COOLS 1.9  // how much faster than a body's a rocket's flame cools
#define FIRE_STIR 7.0
#define FIRE_SMOKE_RISE 5.0  // how fast smoke rises when it is no longer hot (metres / s^2)
constant float3 FIRE_SMOKE_LIT = float3(-0.62, 0.62, 0.48);  // from where light falls on smoke
#define FIRE_TRAIL_WIDENS 1.5 // how fast it swells (its volume, a second)
#define FIRE_TRAIL_RISE 0.7  // the same of a rocket's, which is thin and soon as cold as the air
#define FIRE_COLD_WIDENS 0.7 // the same two of cold smoke
#define FIRE_COLD_RISE 1.8
#define FIRE_SWELL 26.0      // how fast a burst's hot gas swells at first (its volume, a second)

// A look into a grid (`at` from 0 to 1): nothing is outside a body's box; the ground's goes on at its other side.
static float4 fire_look(texture3d<float> grid, float3 at) {
    constexpr sampler round(coord::normalized, filter::linear, s_address::repeat, t_address::clamp_to_edge, r_address::repeat);
    constexpr sampler on_floor(coord::normalized, filter::linear, s_address::clamp_to_zero, t_address::clamp_to_edge, r_address::clamp_to_zero);
    return FIRE_GROUND ? grid.sample(round, at) : FIRE_BURST ? grid.sample(on_floor, at) : grid.sample(fire_box, at);
}
// The cell of a grid of `size` cells for one that may lie beside it.
static uint3 fire_near(int3 p, int3 size) {
    int3 inside = clamp(p, 0, size - 1);
    if (FIRE_GROUND) inside.xz = (p.xz + size.xz) % size.xz;
    return uint3(inside);
}

static float3 fire_flow(texture3d<float> flow, float3 at) { return fire_look(flow, at / float3(FIRE_LOW)).xyz; }

// How often noise repeats in a metre: in the ground's box a whole number of times, as that repeats too.
static float3 fire_often(float3 often, constant Fire &f) {
    if (!FIRE_GROUND) return often;
    float wide = float(FIRE_LOW.x) / f.step.y / 32.0;
    return float3(max(round(often.x * wide), 1.0) / wide, often.y, max(round(often.z * wide), 1.0) / wide);
}

// The noise repeats along its own axes, several times within the burning ground, where the eye finds it
// at once. Cut at a slant the floor hardly meets the same place in it twice.
constant float3x3 FIRE_SLANT = float3x3(float3(0.36, -0.8, 0.48), float3(0.48, 0.6, 0.64), float3(-0.8, 0.0, 0.6));

// A flow without sources or sinks: the curl of a smooth random field that repeats (`at` in its own
// texels, 32 a side).
static float3 fire_noise_flow(texture3d<float> noise, float3 at) {
    const float e = 0.75, s = 1.0 / 32.0;
    float3 x1 = noise.sample(fire_tile, (at + float3(e, 0, 0)) * s).xyz, x0 = noise.sample(fire_tile, (at - float3(e, 0, 0)) * s).xyz;
    float3 y1 = noise.sample(fire_tile, (at + float3(0, e, 0)) * s).xyz, y0 = noise.sample(fire_tile, (at - float3(0, e, 0)) * s).xyz;
    float3 z1 = noise.sample(fire_tile, (at + float3(0, 0, e)) * s).xyz, z0 = noise.sample(fire_tile, (at - float3(0, 0, e)) * s).xyz;
    return float3((y1.z - y0.z) - (z1.y - z0.y), (z1.x - z0.x) - (x1.z - x0.z), (x1.y - x0.y) - (y1.x - y0.x)) / (2.0 * e);
}

// The fine grid in tiles of 8 x 8 x 4 cells: the gas is worked out only in those with hot gas in or
// near them. `tiles` holds for each whether fuel fell in it, then for how many more steps it is
// worked out; `work` the size of the dispatch over them (3 values), then their numbers.
#define FIRE_TILES (FIRE_LOW * 2 / int3(8, 8, 4))
#define FIRE_TILE_COUNT uint(FIRE_TILES.x * FIRE_TILES.y * FIRE_TILES.z)

static uint fire_tile_of(int3 cell) {
    int3 t = cell / int3(8, 8, 4);
    return uint((t.z * FIRE_TILES.y + t.y) * FIRE_TILES.x + t.x);
}
static uint3 fire_tile_cell(uint tile, uint3 in_tile) {
    uint3 size = uint3(FIRE_TILES);
    return uint3(tile % size.x, tile / size.x % size.y, tile / (size.x * size.y)) * uint3(8, 8, 4) + in_tile;
}

// The flow's grid in groups of 8 x 8 x 4 cells: the air is worked out only near hot gas, and rests
// elsewhere. A group left goes on for two steps, its air laid to rest (FIRE_REST with its number in
// `work`), so that no old flow stays in it.
#define FIRE_GROUPS (FIRE_LOW / int3(8, 8, 4))
#define FIRE_REST 0x80000000u
struct FireAir { uint3 id; bool rests; };
static FireAir fire_air_cell(uint group, uint3 in_group) {
    uint3 size = uint3(FIRE_GROUPS);
    uint n = group & ~FIRE_REST;
    return { uint3(n % size.x, n / size.x % size.y, n / (size.x * size.y)) * uint3(8, 8, 4) + in_group, (group & FIRE_REST) != 0 };
}

// A new fire's grids: no gas, no fuel, still air.
kernel void fire_new(texture3d<float, access::write> a [[texture(0)]], texture3d<float, access::write> b [[texture(1)]], texture3d<float, access::write> c [[texture(2)]],
                     device uint *fuel [[buffer(0)]], device uint *tiles [[buffer(1)]], device uint *air [[buffer(2)]], uint3 id [[thread_position_in_grid]]) {
    a.write(float4(0.0), id);
    b.write(float4(0.0), id);
    c.write(float4(0.0), id);
    uint n = (id.z * uint(FIRE_LOW.y) * 2 + id.y) * uint(FIRE_LOW.x) * 2 + id.x;
    if (FIRE_BODY) fuel[n] = 0;
    if (n < 2 * FIRE_TILE_COUNT) tiles[n] = 0;
    if (n < uint(FIRE_GROUPS.x * FIRE_GROUPS.y * FIRE_GROUPS.z)) air[n] = 2;     // all of its air laid to rest
}

kernel void fire_reset(device uint *work [[buffer(0)]], device uint *air_work [[buffer(1)]], uint id [[thread_position_in_grid]]) {
    work[0] = air_work[0] = 0;
    work[1] = work[2] = air_work[1] = air_work[2] = 1;
}

kernel void fire_air(texture3d<float> where [[texture(0)]], device uint *left [[buffer(0)]], device atomic_uint *work [[buffer(1)]],
                     constant int4 &shift [[buffer(2)]], uint id [[thread_position_in_grid]]) {
    // Within some 8 cells of gas. `where` reaches a block (2 cells) further than the gas, so every
    // other block tells.
    int3 first = int3(fire_air_cell(id, uint3(0)).id) + shift.xyz, blocks = FIRE_LOW / 2;
    int3 low = (first - 6 + 256) / 2 - 128, high = (first + int3(7, 7, 3) + 6 + 256) / 2 - 128;
    if (!FIRE_GROUND) { low = max(low, 0); high = min(high, blocks - 1); }
    bool hot = false;
    for (int z = low.z; z <= high.z && !hot; z += 2) for (int y = low.y; y <= high.y && !hot; y += 2) for (int x = low.x; x <= high.x && !hot; x += 2)
        hot = where.read(fire_near(int3(x, y, z), blocks)).r != 0.0;
    uint was = left[id];
    left[id] = hot ? 2 : was > 0 ? was - 1 : 0;
    if (hot || was > 0) atomic_store_explicit(&work[3 + atomic_fetch_add_explicit(&work[0], 1, memory_order_relaxed)], hot ? id : id | FIRE_REST, memory_order_relaxed);
}

// Which tiles a step works out: with fuel, or with hot gas so near that a step can carry it in, and
// for two steps more, so that neither of the two grids the steps go between keeps old gas.
kernel void fire_tiles(texture3d<float> where [[texture(0)]], device uint *tiles [[buffer(0)]], device atomic_uint *work [[buffer(1)]],
                       constant int4 &shift [[buffer(2)]], uint id [[thread_position_in_grid]]) {
    int3 first = int3(fire_tile_cell(id, uint3(0))) + 2 * shift.xyz, blocks = FIRE_LOW / 2;
    // `where` reaches a block further than the gas; with 4 cells more no gas is fast enough.
    int3 low = (first - 4 + 256) / 4 - 64, high = (first + int3(7, 7, 3) + 4 + 256) / 4 - 64;
    if (!FIRE_GROUND) { low = max(low, 0); high = min(high, blocks - 1); }
    bool hot = FIRE_GROUND ? first.y == 0 : tiles[id] != 0;
    for (int z = low.z; z <= high.z && !hot; z++) for (int y = low.y; y <= high.y && !hot; y++) for (int x = low.x; x <= high.x && !hot; x++)
        hot = where.read(fire_near(int3(x, y, z), blocks)).r != 0.0;
    if (shift.w != 0) tiles[id] = 0;                                    // the frame's last step
    uint left = tiles[FIRE_TILE_COUNT + id];
    tiles[FIRE_TILE_COUNT + id] = hot ? 2 : left > 0 ? left - 1 : 0;
    if (hot || left > 0) atomic_store_explicit(&work[3 + atomic_fetch_add_explicit(&work[0], 1, memory_order_relaxed)], id, memory_order_relaxed);
}

// The burning surface's points (in the fine grid's cells, w how strongly they burn) into the cells
// around each, as fuel (1024: a full cell).
kernel void fire_fuel(const device float4 *points [[buffer(0)]], device atomic_uint *fuel [[buffer(1)]], device atomic_uint *tiles [[buffer(2)]],
                      uint id [[thread_position_in_grid]]) {
    float4 p = points[id];
    int3 size = FIRE_LOW * 2, near = int3(floor(p.xyz));
    for (int z = -1; z <= 1; z++) for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        // (Puffs only tell the tiles around them: `fire_burn` finds the fuel by itself.)
        int3 c = near + int3(x, y, z) * (FIRE_PUFFED ? 5 : 1);
        if (any(c < 0) || any(c >= size)) continue;
        if (FIRE_PUFFED) { atomic_store_explicit(&tiles[fire_tile_of(c)], 1, memory_order_relaxed); continue; }
        float w = p.w * saturate(1.5 - length(float3(c) + 0.5 - p.xyz));
        if (w <= 0.0) continue;
        atomic_fetch_add_explicit(&fuel[(c.z * size.y + c.y) * size.x + c.x], uint(w * 1340.0), memory_order_relaxed);
        atomic_store_explicit(&tiles[fire_tile_of(c)], 1, memory_order_relaxed);
    }
}

kernel void fire_curl(texture3d<float> flow [[texture(0)]], texture3d<float, access::write> curl [[texture(1)]],
                      const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_air_cell(work[3 + tile.x], in_tile).id;
    int3 p = int3(id);
    float3 x1 = flow.read(fire_near(p + int3(1, 0, 0), FIRE_LOW)).xyz, x0 = flow.read(fire_near(p - int3(1, 0, 0), FIRE_LOW)).xyz;
    float3 y1 = flow.read(fire_near(p + int3(0, 1, 0), FIRE_LOW)).xyz, y0 = flow.read(fire_near(p - int3(0, 1, 0), FIRE_LOW)).xyz;
    float3 z1 = flow.read(fire_near(p + int3(0, 0, 1), FIRE_LOW)).xyz, z0 = flow.read(fire_near(p - int3(0, 0, 1), FIRE_LOW)).xyz;
    float3 c = 0.5 * float3((y1.z - y0.z) - (z1.y - z0.y), (z1.x - z0.x) - (x1.z - x0.z), (x1.y - x0.y) - (y1.x - y0.x));
    curl.write(float4(c, length(c)), id);
}

// The flow carried along by itself, and what drives it: the hot gas rises, whirls keep turning, and
// the air is never quite still.
kernel void fire_move(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> curl [[texture(2)]],
                      texture3d<float> noise [[texture(3)]], texture3d<float, access::write> out [[texture(4)]],
                      constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]], constant FireJet &jet [[buffer(3), function_constant(FIRE_PUFFED)]],
                      uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    FireAir air = fire_air_cell(work[3 + tile.x], in_tile);
    uint3 id = air.id;
    if (air.rests) { out.write(float4(0.0), id); return; }
    float dt = f.step.x, metre = f.step.y;
    float3 size = float3(FIRE_LOW), p = float3(id) + 0.5, q = p + f.shift.xyz;
    float3 v = fire_flow(flow, q - dt * fire_flow(flow, q));
    float hot = fire_look(heat, q / size).r;
    float smoke = FIRE_SMOKE ? fire_look(heat, q / size).b : 0.0;
    if (!FIRE_PLASMA) v.y += dt * (FIRE_REMAINS ? 2.6 : FIRE_GROUND ? 2.0 : FIRE_BURST ? 1.7 : 1.0) * FIRE_RISE * metre * hot;
    if (FIRE_SMOKE) v.y += dt * (FIRE_TRAIL ? FIRE_TRAIL_RISE : FIRE_COLD ? FIRE_COLD_RISE : FIRE_SMOKE_RISE) * metre * smoke;
    float4 turning = fire_look(curl, q / size);
    if (turning.w > 0.4) {
        float3 e = float3(1.0, 0.0, 0.0);
        float3 toward = float3(fire_look(curl, (q + e.xyy) / size).w - fire_look(curl, (q - e.xyy) / size).w,
                               fire_look(curl, (q + e.yxy) / size).w - fire_look(curl, (q - e.yxy) / size).w,
                               fire_look(curl, (q + e.yyx) / size).w - fire_look(curl, (q - e.yyx) / size).w);
        v += dt * (FIRE_REMAINS ? 0.4 : 1.0) * FIRE_CURL * cross(toward / (length(toward) + 1e-3), turning.xyz);
    }
    // Two sizes of stirring, fixed in the world and drifting up: by the heat, and a breath of the
    // larger everywhere.
    float3 world = (p + f.origin.xyz) / metre;
    float3 stir = fire_noise_flow(noise, world * fire_often(11.0, f) - float3(0.0, 9.0 * f.step.z, 0.0) + f.shift.w);
    if (hot > 0.02) stir += 0.6 * fire_noise_flow(noise, world * fire_often(26.0, f) - float3(3.0 * f.step.z, 24.0 * f.step.z, 0.0) + f.shift.w);
    // (Cold smoke has nothing but this to keep it rolling once it is shot out: in whirls as large as its billows.)
    if (FIRE_COLD && smoke > 0.01) stir += 2.2 * fire_noise_flow(noise, world * 4.5 - float3(0.0, 3.0 * f.step.z, 1.5 * f.step.z) + f.shift.w);
    v += dt * metre * stir * (FIRE_REMAINS || FIRE_PLASMA ? 0.45 : 1.0) * FIRE_STIR * (0.05 + smoothstep(0.02, 0.5, hot) + (FIRE_SMOKE ? (FIRE_TRAIL || FIRE_COLD ? 0.9 : 0.35) * smoke : 0.0));
    v *= exp(-dt * mix(2.2, 0.7, saturate(hot * 2.0 + smoke)));
    if (FIRE_JET) {
        // The puffs take the air along, the young ones hard; further on it goes its own way more and more.
        FireStream s = fire_stream(jet, p);
        float wide = max(s.wide, 1.3) / s.wide;                         // (not lost between the cells)
        float pull = (1.0 - smoothstep(0.5 * wide, 1.15 * wide, s.off)) * mix(60.0, FIRE_PLASMA ? 34.0 : 9.0, smoothstep(0.0, 0.6, s.age));
        // Whirls that fly with the fuel tear it apart, the more the older it is.
        float3 torn = s.age > 0.03 && pull > 0.0 ? fire_noise_flow(noise, fire_aboard(s, jet, f, 17.0)) + 0.5 * fire_noise_flow(noise, fire_aboard(s, jet, f, 41.0)) : float3(0.0);
        float3 sent = s.way * (1.0 - 0.25 * s.age) + torn * length(s.way) * (FIRE_PLASMA ? 0.5 : 1.6) * smoothstep(0.0, 0.7, s.age);
        v = mix(v, sent, 1.0 - exp(-dt * pull));
    }
    if (FIRE_BURST) {
        // What flies takes the air along; what lies on the ground leaves it alone.
        FireGob g = fire_gob(jet, p, metre);
        float fast = length(g.way), pull = 34.0 * smoothstep(0.0, 0.5, g.burns) * smoothstep(0.4, 1.6, fast / metre);
        // (A rocket's puffs are new ones each step: by their own places in the noise its trail would be the same all along.)
        float3 within = FIRE_TRAIL ? world : g.within;
        float3 torn = pull > 0.0 ? fire_noise_flow(noise, within * 19.0 + f.shift.w) + 0.5 * fire_noise_flow(noise, within * 43.0 + f.shift.w) : float3(0.0);
        v = mix(v, g.way + 0.9 * torn * fast, 1.0 - exp(-dt * pull));
    }
    // Calm at the box's sides, so nothing is thrown back from them; the ground's has only a top.
    float3 side = min(p, size - p);
    v *= FIRE_GROUND ? smoothstep(0.0, 4.0, size.y - p.y) : smoothstep(0.0, 4.0, min(side.x, side.z)) * smoothstep(0.0, 3.0, FIRE_BURST ? size.y - p.y : side.y);
    v = clamp(v, (FIRE_PLASMA ? -12.0 : -8.0) * metre, (FIRE_PLASMA ? 12.0 : 8.0) * metre);
    out.write(float4(v, 0.0), id);
}

// What flows out of each cell, less what burning gas swells by.
kernel void fire_spread(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    FireAir air = fire_air_cell(work[3 + tile.x], in_tile);
    uint3 id = air.id;
    if (air.rests) { out.write(float4(0.0), id); return; }
    int3 p = int3(id);
    // (Nothing flows through a floor: under it the flow is taken to come up as it goes down over it.)
    float under = flow.read(fire_near(p - int3(0, 1, 0), FIRE_LOW)).y * (FIRE_FLOOR && p.y == 0 ? -1.0 : 1.0);
    float d = 0.5 * (flow.read(fire_near(p + int3(1, 0, 0), FIRE_LOW)).x - flow.read(fire_near(p - int3(1, 0, 0), FIRE_LOW)).x
                   + flow.read(fire_near(p + int3(0, 1, 0), FIRE_LOW)).y - under
                   + flow.read(fire_near(p + int3(0, 0, 1), FIRE_LOW)).z - flow.read(fire_near(p - int3(0, 0, 1), FIRE_LOW)).z);
    float2 hot = fire_look(heat, (float3(id) + 0.5 + f.shift.xyz) / float3(FIRE_LOW)).rg;
    float swells = 2.5 * smoothstep(0.5, 1.0, hot.r) * (1.0 - hot.g);
    // (A rocket's smoke takes air in and widens, which the grid is too coarse to stir in.)
    if (FIRE_TRAIL || FIRE_COLD) swells += (FIRE_COLD ? FIRE_COLD_WIDENS : FIRE_TRAIL_WIDENS) * smoothstep(0.1, 0.6, fire_look(heat, (float3(id) + 0.5 + f.shift.xyz) / float3(FIRE_LOW)).b);
    else if (FIRE_BURST) swells += FIRE_SWELL * f.head.w * smoothstep(0.2, 0.8, hot.r);
    out.write(float4(d - swells), id);
}

// The pressure that makes the flow keep its volume is found on a grid half as fine each way, which
// far fewer rounds even out, and only finished on the flow's: `fire_half` gives it what flows out
// (a cell twice as wide counts four times), `fire_lift` brings its pressure back.
kernel void fire_half(texture3d<float> spread [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    out.write(4.0 * fire_look(spread, (2.0 * float3(id) + 1.0) / float3(FIRE_LOW)), id);
}
kernel void fire_lift(texture3d<float> pressure [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], texture3d<float, access::write> other [[texture(2)]],
                      uint3 id [[thread_position_in_grid]]) {
    float4 there = fire_look(pressure, (float3(id) + 0.5) / float3(FIRE_LOW));
    // Where the air rests it stays as it is, in both of the grids the last rounds go between.
    out.write(there, id);
    other.write(there, id);
}

// A round of it on the half grid. `move`: how far the box moved, in this grid's cells; w 1: a new fire.
kernel void fire_press(texture3d<float> pressure [[texture(0)]], texture3d<float> spread [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                       constant float4 &move [[buffer(0)]], uint3 id [[thread_position_in_grid]]) {
    int3 size = int3(out.get_width(), out.get_height(), out.get_depth()), p = int3(id);
    float sum = 0.0;
    const int3 around[6] = { int3(1, 0, 0), int3(-1, 0, 0), int3(0, 1, 0), int3(0, -1, 0), int3(0, 0, 1), int3(0, 0, -1) };
    bool moved = any(move.xyz != 0.0);
    // Open on all sides, but for a floor: no pressure outside, and none yet in a new fire.
    for (int i = 0; i < 6 && move.w == 0.0; i++) {
        int3 n = p + around[i];
        if (moved) sum += fire_look(pressure, (float3(n) + 0.5 + move.xyz) / float3(size)).r;
        else if (FIRE_GROUND ? n.y < size.y : all(n >= (FIRE_BURST ? int3(0, -1, 0) : int3(0))) && all(n < size)) sum += pressure.read(fire_near(n, size)).r;
    }
    out.write(float4((sum - spread.read(id).r) / 6.0), id);
}

// A round of it on the flow's grid.
kernel void fire_finish(texture3d<float> pressure [[texture(0)]], texture3d<float> spread [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_air_cell(work[3 + tile.x], in_tile).id;
    float sum = 0.0;
    if (FIRE_GROUND) {
        int3 p = int3(id);
        sum = pressure.read(fire_near(p + int3(1, 0, 0), FIRE_LOW)).r + pressure.read(fire_near(p - int3(1, 0, 0), FIRE_LOW)).r
            + pressure.read(fire_near(p + int3(0, 0, 1), FIRE_LOW)).r + pressure.read(fire_near(p - int3(0, 0, 1), FIRE_LOW)).r
            + pressure.read(fire_near(p - int3(0, 1, 0), FIRE_LOW)).r + (p.y + 1 < FIRE_LOW.y ? pressure.read(id + uint3(0, 1, 0)).r : 0.0);
        out.write(float4((sum - spread.read(id).r) / 6.0), id);
        return;
    }
    if (id.x + 1 < uint(FIRE_LOW.x)) sum += pressure.read(id + uint3(1, 0, 0)).r;
    if (id.x > 0) sum += pressure.read(id - uint3(1, 0, 0)).r;
    if (id.y + 1 < uint(FIRE_LOW.y)) sum += pressure.read(id + uint3(0, 1, 0)).r;
    if (id.y > 0) sum += pressure.read(id - uint3(0, 1, 0)).r;
    else if (FIRE_BURST) sum += pressure.read(id).r;
    if (id.z + 1 < uint(FIRE_LOW.z)) sum += pressure.read(id + uint3(0, 0, 1)).r;
    if (id.z > 0) sum += pressure.read(id - uint3(0, 0, 1)).r;
    out.write(float4((sum - spread.read(id).r) / 6.0), id);
}

kernel void fire_settle(texture3d<float> flow [[texture(0)]], texture3d<float> pressure [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    FireAir air = fire_air_cell(work[3 + tile.x], in_tile);
    uint3 id = air.id;
    if (air.rests) { out.write(float4(0.0), id); return; }
    int3 p = int3(id);
    float3 push = 0.5 * float3(pressure.read(fire_near(p + int3(1, 0, 0), FIRE_LOW)).r - pressure.read(fire_near(p - int3(1, 0, 0), FIRE_LOW)).r,
                               pressure.read(fire_near(p + int3(0, 1, 0), FIRE_LOW)).r - pressure.read(fire_near(p - int3(0, 1, 0), FIRE_LOW)).r,
                               pressure.read(fire_near(p + int3(0, 0, 1), FIRE_LOW)).r - pressure.read(fire_near(p - int3(0, 0, 1), FIRE_LOW)).r);
    out.write(float4(flow.read(id).xyz - push, 0.0), id);
}

// The flow at a fine cell, in fine cells a second, with whirls too small for the flow's grid where
// the gas is hot.
static float3 fire_fine_flow(texture3d<float> flow, texture3d<float> noise, constant Fire &f, float3 p, float hot) {
    float3 v = fire_flow(flow, 0.5 * p);
    if (hot <= 0.03) return 2.0 * v;
    float3 world = (0.5 * p + f.origin.xyz) / f.step.y;
    float3 fine = fire_noise_flow(noise, world * fire_often(FIRE_DETAIL * 58.0, f) - FIRE_DETAIL * float3(0.0, 62.0 * f.step.z, 0.0) + f.shift.w);
    return 2.0 * (v + f.step.y * (FIRE_REMAINS ? 0.16 : 0.42) * fine * smoothstep(0.03, 0.4, hot));
}

// The gas carried by the flow (its heat; its soot, 0 where it has just caught fire): first there...
kernel void fire_carry(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> noise [[texture(2)]],
                       texture3d<float, access::write> out [[texture(3)]], constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]],
                       uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_tile_cell(work[3 + tile.x], in_tile);
    float3 size = float3(FIRE_LOW * 2), p = float3(id) + 0.5, q = p + 2.0 * f.shift.xyz;
    float4 here = fire_look(heat, q / size);
    float3 v = fire_fine_flow(flow, noise, f, p, FIRE_SMOKE ? max(here.r, (FIRE_COLD ? 0.6 : 0.3) * here.b) : here.r);
    out.write(fire_look(heat, (q - f.step.x * v) / size), id);
}

// ... then with half of what going there and back again loses given back (MacCormack), no further
// than the values it came from; burning, cooling and new fire.
kernel void fire_burn(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> noise [[texture(2)]],
                      texture3d<float> carried [[texture(3)]], texture3d<float, access::write> out [[texture(4)]],
                      constant Fire &f [[buffer(0)]], device uint *fuel [[buffer(1)]], const device uint *work [[buffer(2)]],
                      constant int4 &shift [[buffer(3)]], constant FireJet &jet [[buffer(4), function_constant(FIRE_PUFFED)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_tile_cell(work[3 + tile.x], in_tile);
    float dt = f.step.x;
    int3 whole = FIRE_LOW * 2;
    float3 size = float3(whole), p = float3(id) + 0.5, q = p + 2.0 * f.shift.xyz;
    float4 brought = carried.read(id);
    float2 gas = brought.rg;
    float smoke = FIRE_SMOKE ? brought.b : 0.0;
    if (gas.r > 0.004 || smoke > 0.01) {
        float4 here = fire_look(heat, q / size);
        float2 was = here.rg;
        float3 v = fire_fine_flow(flow, noise, f, p, FIRE_SMOKE ? max(here.r, (FIRE_COLD ? 0.6 : 0.3) * here.b) : here.r);
        float4 again = fire_look(carried, (p + dt * v) / size);
        float2 back = again.rg, thick = float2(10.0, 0.0);
        int3 c = int3(floor(q - dt * v - 0.5));
        float2 least = float2(10.0), most = float2(0.0);
        for (int i = 0; i < 8; i++) {
            float4 near = heat.read(fire_near(c + int3(i & 1, i >> 1 & 1, i >> 2), whole));
            least = min(least, near.rg);
            most = max(most, near.rg);
            if (FIRE_SMOKE) thick = float2(min(thick.x, near.b), max(thick.y, near.b));
        }
        gas = clamp(gas + 0.5 * (was - back), least, most);
        if (FIRE_SMOKE) smoke = clamp(smoke + 0.5 * (here.b - again.b), thick.x, thick.y);
    }
    if (f.origin.w > 0.0) { gas = float2(0.0); smoke = 0.0; }
    // It cools the faster the hotter it is (it glows), and where cold air is mixed in.
    // Flames die out before a person's face.
    float face = FIRE_BODY && f.head.w > 0.0 ? 1.0 - smoothstep(0.8, 1.3, distance(0.5 * p, f.head.xyz) / f.head.w) : 0.0;
    // (Plasma is out as soon as it has left its jet, or it would hang in the air as a smoke.)
    if (FIRE_PLASMA) gas.r = max(gas.r - dt * (3.5 + 5.0 * gas.r), 0.0);
    else gas.r = max(gas.r - dt * (1.9 + 2.4 * gas.r * gas.r) * (FIRE_GROUND ? 0.45 : FIRE_JET ? 0.6 : FIRE_REMAINS ? 0.42 : FIRE_TRAIL ? FIRE_TRAIL_COOLS : FIRE_BURST ? 0.5 : 1.0 + 2.5 * face), 0.0);
    gas.g = gas.r > 0.0 ? saturate(gas.g + dt * 11.0 * (1.0 - gas.g)) : gas.g * exp(-dt * 2.5);
    if (FIRE_TRAIL) {
        // The flame is short, so all it leaves comes at once.
        smoke += (1.0 - smoke) * (1.0 - exp(-dt * 60.0 * smoothstep(0.0, 0.06, gas.r) * (1.0 - smoothstep(0.1, 0.36, gas.r))));
        smoke = max(smoke * exp(-dt * 0.9) - dt * 0.05, 0.0);
    } else if (FIRE_COLD) {
        smoke = max(smoke * exp(-dt * 0.5) - dt * 0.05, 0.0);
    } else if (FIRE_SMOKE) {
        // What cools leaves its soot behind, which thins out in the end.
        // (Not at once, or the ball is wrapped in it before it has burned.)
        smoke += (1.0 - smoke) * (1.0 - exp(-dt * 14.0 * smoothstep(0.02, 0.13, jet.count.z) * smoothstep(0.0, 0.06, gas.r) * (1.0 - smoothstep(0.16, 0.5, gas.r))));
        smoke = max(smoke * exp(-dt * 0.3) - dt * 0.04, 0.0);
    }
    // The fire on the surface: low all over, higher in patches that wander over it.
    float burning = saturate(1.75 - 0.5 * p.y);                         // the ground: its two lowest cells and a bit
    float young = 1.0;
    FireStream s;
    if (FIRE_JET) {
        // The fuel burns all along its way, less and in fewer places the longer it flies.
        s = fire_stream(jet, 0.5 * p);
        burning = (1.0 - smoothstep(0.1, 0.95, s.off * s.wide / max(s.wide, 0.9))) * (1.0 - smoothstep(0.7, 1.0, s.age));
        young = 1.0 - smoothstep(0.0, 0.3, s.age);
        // Hottest along its middle line, and weaker all the way to its end.
        if (FIRE_PLASMA) burning = exp(-2.4 * s.off * s.off) * (1.0 - 0.3 * s.age) * (1.0 - smoothstep(0.3, 1.0, s.age));
    }
    FireGob g;
    float pool = 0.0;
    if (FIRE_BURST) {
        g = fire_gob(jet, 0.5 * p, f.step.y);
        if (FIRE_REMAINS && g.burns > 0.0) {
            // Ragged at their sides, not round.
            float3 slant = FIRE_SLANT * (0.5 * p / f.step.y);
            g.burns = saturate(g.burns * (1.0 + 0.9 * noise.sample(fire_tile, (slant * 21.0 + f.shift.w) / 32.0).x + 0.6 * noise.sample(fire_tile, (slant * 30.0 + f.shift.w) / 32.0).w));
        }
        burning = smoothstep(0.0, FIRE_REMAINS ? 0.6 : 0.45, g.burns);
        young = FIRE_REMAINS ? 0.7 : 0.35;                                                   // it burns among its own soot from the start
        // The pool on the ground, ragged at its side, drying up in patches from there inward.
        float3 at = 0.5 * p - f.head.xyz;
        float off = length(at.xz) / max(jet.count.y, 0.1);
        if (!FIRE_TRAIL && !FIRE_COLD && p.y < 4.0 && off < 1.0) {
            float3 slant = FIRE_SLANT * (at / f.step.y);
            float ragged = noise.sample(fire_tile, (slant * 9.0 + f.shift.w) / 32.0).x + 0.6 * noise.sample(fire_tile, (slant * 13.0 + f.shift.w) / 32.0).w;
            float left = 1.0 - smoothstep(0.55, 0.95, off + 0.3 * ragged);
            pool = left * saturate(2.0 - 0.6 * p.y) * smoothstep(0.0, 0.3, 1.25 - 0.45 * off + 0.35 * ragged - 1.6 * jet.count.z);
        }
        burning = max(burning, pool);
    }
    if (FIRE_BODY) {
        uint cell = (id.z * whole.y + id.y) * whole.x + id.x;
        burning = saturate(float(fuel[cell]) / 1024.0) * f.step.w;
        if (shift.w != 0) fuel[cell] = 0;                               // the frame's last step
    }
    if (burning > 0.0) {
        float3 world = (0.5 * p + f.origin.xyz) / f.step.y;
        float slow = noise.sample(fire_tile, (world * fire_often(13.0, f) + float3(0.0, -2.2 * f.step.z, 0.7 * f.step.z) + f.shift.w) / 32.0).x;
        float3 at = world * 37.0 + float3(1.1 * f.step.z, -9.0 * f.step.z, 0.0);
        if (FIRE_GROUND) {
            // At a slant that fits the box, which repeats too: whole numbers each way across it, and
            // chosen so that no two places within it meet the same noise. Time goes across both.
            float3 of_box = 32.0 * world * f.step.y / float(FIRE_LOW.x);
            at = of_box.x * float3(3.0, 1.0, 0.0) + of_box.z * float3(-1.0, 1.0, 3.0) + (world.y * 37.0 - 9.0 * f.step.z) * float3(0.29, -0.87, 0.39);
        }
        float quick = noise.sample(fire_tile, (at + f.shift.w) / 32.0).y;
        float patches = mix(0.42 + 0.3 * quick, 1.0, smoothstep(-0.12, 0.36, slow + 0.4 * quick));
        // The ground's stand apart in a low fire that burns all over: the air between them comes down
        // and in, and draws each into tongues.
        if (FIRE_GROUND) patches = max(0.5 + 0.2 * quick, smoothstep(0.0, 0.3, slow + 0.35 * quick));
        if (FIRE_JET) {
            float torn = noise.sample(fire_tile, fire_aboard(s, jet, f, 30.0) / 32.0).x + 0.6 * noise.sample(fire_tile, fire_aboard(s, jet, f, 34.0) / 32.0).w;
            patches = mix(1.0, (FIRE_PLASMA ? 0.6 : 0.15) + (FIRE_PLASMA ? 0.4 : 0.85) * smoothstep(-0.4, 0.3, torn), smoothstep(0.03, 0.5, s.age));
        }
        if (FIRE_BURST) {
            float3 within = FIRE_TRAIL ? world : g.within;
            float torn = noise.sample(fire_tile, (within * 24.0 + f.shift.w) / 32.0).x + 0.6 * noise.sample(fire_tile, (within * 30.0 + float3(0.0, -7.0 * f.step.z, 0.0) + f.shift.w) / 32.0).w;
            // (The pool in tongues, as the ground's.)
            patches = FIRE_REMAINS ? mix(0.55 + 0.3 * quick, 1.0, smoothstep(-0.15, 0.3, slow + 0.4 * quick)) : pool >= burning ? max(0.3 + 0.3 * quick, smoothstep(0.0, 0.35, slow + 0.35 * quick)) : FIRE_TRAIL ? 0.7 + 0.3 * smoothstep(-0.3, 0.6, torn) : 0.1 + 0.9 * smoothstep(-0.3, 0.6, torn);
        }
        float lit = burning * patches;
        if (FIRE_COLD) smoke = max(smoke, saturate(1.2 * lit));
        else {
        // (Fuel that has flown a while burns among its own soot.)
        // (A rocket's glows from the nozzle on: clear at first, its flame would hang far behind it.)
        gas.g = FIRE_TRAIL ? max(gas.g, 0.85 * saturate(lit * 1.4)) : mix(gas.g, 0.0, saturate(lit * 1.4) * young);
        // (A burst's ball is hottest in its middle, where the fuel is.)
        gas.r = max(gas.r, saturate(lit * (FIRE_BURST && pool < burning ? 0.62 + 0.5 * smoothstep(0.2, 0.9, g.burns) : 1.1)));
        }
    }
    // How much of the light its smoke hides from here (lit from the side and above: from right above, all
    // that is seen of it would be as light), so that the picture need not look for it on each way.
    float hidden = 0.0;
    if (FIRE_SMOKE && smoke > 0.01) {
        float3 to = 2.0 * FIRE_SMOKE_LIT;
        hidden = 1.0 - exp(-1.9 * (0.7 * fire_look(heat, (q + 2.5 * to) / size).b + fire_look(heat, (q + 6.0 * to) / size).b + fire_look(heat, (q + 12.0 * to) / size).b));
    }
    out.write(float4(gas, smoke, hidden), id);
}

// The fire's light: the box in FIRE_PARTS (the ground's: a tile each), each a light at its middle (by how much burns where)
// as strong as what burns in it. xyz in cells, w the strength; eased, as the eye does not see single
// steps. First a layer of a part for each thread (behind the lights in their buffer)...
constant int3 FIRE_PARTS = FIRE_BODY || FIRE_BURST ? int3(2, 3, 2) : int3(FIRE_ACROSS, 1, FIRE_ACROSS);
constant int FIRE_LIGHTS = FIRE_PARTS.x * FIRE_PARTS.y * FIRE_PARTS.z;
#define FIRE_LAYERS 12
kernel void fire_glow_layers(texture3d<float> heat [[texture(0)]], texture3d<float> where [[texture(1)]], device float4 *lights [[buffer(0)]],
                             uint id [[thread_position_in_grid]]) {
    int light = int(id) / FIRE_LAYERS, z = int(id) % FIRE_LAYERS;
    int3 part = int3(light % FIRE_PARTS.x, light / FIRE_PARTS.x % FIRE_PARTS.y, light / (FIRE_PARTS.x * FIRE_PARTS.y)), count = int3(12, 11, FIRE_LAYERS);
    float3 across = float3(FIRE_LOW) / float3(FIRE_PARTS) / float3(count), first = float3(part * count) * across;
    float4 sum = float4(0.0);
    for (int y = 0; y < count.y; y++) for (int x = 0; x < count.x; x++) {
        float3 at = first + (float3(x, y, z) + 0.5) * across;
        if (where.read(uint3(at) / 2).r == 0.0) continue;
        float2 gas = fire_look(heat, at / float3(FIRE_LOW)).rg;
        sum += gas.r * gas.r * gas.r * gas.g * float4(at, 1.0);
    }
    lights[FIRE_LIGHTS + id] = sum * across.x * across.y * across.z;
}

// ... then together.
kernel void fire_light(device float4 *lights [[buffer(0)]], constant Fire &f [[buffer(1)]], uint id [[thread_position_in_grid]]) {
    // (A rocket's flame is too small in its long box to be found so, and is known.)
    if (FIRE_TRAIL) { lights[id] = float4(f.head.xyz, id == 0 ? f.head.w : 0.0); return; }
    float4 sum = float4(0.0);
    for (int i = 0; i < FIRE_LAYERS; i++) sum += lights[FIRE_LIGHTS + id * FIRE_LAYERS + i];
    float metre = f.step.y;
    float4 now = float4(sum.xyz / max(sum.w, 1e-4), sum.w / (metre * metre * metre));      // cubic metres
    float4 before = lights[id] - float4(f.shift.xyz, 0.0);
    float share = f.origin.w > 0.0 || before.w <= 1e-7 ? 1.0 : 1.0 - exp(-f.step.x / 0.035);
    lights[id] = now.w <= 1e-7 ? float4(before.xyz, before.w * (1.0 - share)) : mix(before, now, share);
}

// Where there is hot gas, in blocks of 2 cells a side: first the blocks with any in them...
kernel void fire_find(texture3d<float> heat [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    float most = 0.0;
    // Between the fine cells, each look the middle of eight of them.
    for (int i = 0; i < 8; i++) {
        float4 gas = fire_look(heat, (float3(id) * 2.0 + 0.5 + float3(i & 1, i >> 1 & 1, i >> 2)) / float3(FIRE_LOW));
        most = max(most, FIRE_SMOKE ? max(gas.r, gas.b - 0.03) : gas.r);
    }
    out.write(float4(most > 0.002), id);
}

// ... then with the blocks around them: elsewhere a picture's way through the box goes in long
// strides and misses nothing.
kernel void fire_where(texture3d<float> found [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    bool any_near = false;
    for (int i = 0; i < 27 && !any_near; i++) {
        int3 p = int3(id) + int3(i % 3, i / 3 % 3, i / 9) - 1;
        any_near = (FIRE_GROUND ? p.y >= 0 && p.y < FIRE_LOW.y / 2 : all(p >= 0) && all(p < FIRE_LOW / 2)) && found.read(fire_near(p, FIRE_LOW / 2)).r != 0.0;
    }
    out.write(float4(any_near), id);
}

// The ground's map, by its tiles' strengths. The player must see which squares burn, so x, the even low
// fire, fills each and fades out just inside its sides, which stay free for the grid's cursor; y, where
// the flames may stand tall, comes up only further in. How far in differs along the side, as with a
// puddle of fuel: at the same distance everywhere the fade showed as a line.
kernel void fire_map(texture2d<float, access::write> out [[texture(0)]], texture3d<float> noise [[texture(1)]], constant uchar *tiles [[buffer(0)]], uint2 id [[thread_position_in_grid]]) {
    float2 at = (float2(id) + 0.5) * float(FIRE_FIELD) / float2(out.get_width(), out.get_height()), from = floor(at - 0.5), w = at - 0.5 - from;
    float low = 0.0, strong = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 c = int2(i & 1, i >> 1), t = int2(from) + c;
        if (any(t < 0) || any(t >= FIRE_FIELD)) continue;
        float strength = float(tiles[t.y * FIRE_FIELD + t.x]) / 255.0;
        // A tile counts in full soon after it catches, but not at once, or the fire beside it would jump.
        float there = saturate(4.0 * strength), share = there * (c.x == 0 ? 1.0 - w.x : w.x) * (c.y == 0 ? 1.0 - w.y : w.y);
        low += share;
        strong += share * strength;
    }
    // `low` is a half at a side of the area and 1 half a tile in. The fire begins 0.04 to 0.21 of a
    // tile from the side and is whole 0.22 further on. (Squared: it is so bright that half looks like all.)
    float3 there = FIRE_SLANT * float3(at.x, 0.37, at.y);
    float ragged = noise.sample(fire_tile, there * 11.0 / 32.0).x + 0.6 * noise.sample(fire_tile, there * 14.0 / 32.0).w;
    float in = low - 0.5 - 0.17 * saturate(0.5 + 0.8 * ragged), fades = smoothstep(0.04, 0.26, in);
    strong /= max(low, 1e-3);
    out.write(float4(strong * fades * fades, strong * smoothstep(0.08, 0.38, in + 0.08), 0.0, 0.0), id);
}

// The light the burning tiles throw, at the places of a coarse grid over the field: xyz whence it
// comes, w all of it. One look then gives what each pixel would have to add up.
#define FIRE_SPILL 3        // its cells a tile
kernel void fire_spill(texture3d<float, access::write> out [[texture(0)]], constant uchar *tiles [[buffer(0)]], const device float4 *lights [[buffer(1)]],
                       constant int4 &from [[buffer(2)]], constant Fire &f [[buffer(3)]], uint3 id [[thread_position_in_grid]]) {
    int3 cell = int3(id) + from.xyz;
    float tile = float(FIRE_LOW.x) / FIRE_ACROSS, metre = f.step.y;
    float3 place = (float3(cell) + float3(0.5, 0.0, 0.5)) * tile / FIRE_SPILL;
    int2 here = cell.xz / FIRE_SPILL;
    float4 sum = float4(0.0);
    for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++) {
        int2 t = here + int2(x, y);
        if (any(t < 0) || any(t >= FIRE_FIELD)) continue;
        float strength = float(tiles[t.y * FIRE_FIELD + t.x]) / 255.0;
        if (strength == 0.0) continue;
        int2 part = t % FIRE_ACROSS;
        float4 light = lights[part.y * FIRE_ACROSS + part.x];
        float3 to = light.xyz + float3((t - part).x, 0.0, (t - part).y) * tile - place;
        float2 far = to.xz / (2.0 * tile);
        float away = dot(to, to) / (metre * metre), ends = saturate(1.0 - dot(far, far));
        float falls = 0.7 * light.w * strength * ends * ends / (away + 0.12);     // a tile wide, no point
        sum += falls * float4(to / (metre * sqrt(away + 1e-4)), 1.0);
    }
    out.write(sum, uint3(cell));
}

// Where the picture's pixels look into the box: the camera in the world, and a point `far` along the
// way through a point of the screen (x, y from -1 to 1): from + far * (right * x + up * y + ahead).
struct FireView {
    float4 from;        // in cells from the box's first corner; w the cells in a metre
    float4 right;       // w: the picture's first pixel (across)
    float4 up;          // w: the same (down)
    float4 ahead;       // w: how strong the fire's light on what is around it is
    float4 screen;      // the game's projection's size, a depth on screen for one of the camera's, the time
    float4 low, high;   // the corners of what is seen of it: the whole box, or where the ground burns; low.w: how much further its light goes, in tiles or, a flame thrower's and a burst's, in metres
};

// What hot soot glows: a black body's red, green and blue (linear) at `heat` (0 to 1), 1 for the
// red of the hottest.
static float3 fire_glow(float heat) {
    float kelvin = mix(1150.0, 1960.0, heat);
    const float3 waves = float3(0.0235, 0.0262, 0.0310) * 1e6;         // 14388 / micrometres
    return exp(waves / 1960.0 * float3(1.0) - waves / kelvin) * float3(1.0, 0.29, 0.030);
}

// What a jet of plasma glows a metre, where its gas is `h` hot (0 to 1) and `s` metres from its mouth: lime at its sides, then
// pale yellow, and a white core with a breath of violet, in which knots stand as in a rocket's jet. `streak`: how much of a bright thread is here.
static float3 plasma_glow(float h, float s, float streak) {
    float knots = 0.5 + 0.5 * cos(6.2832 * s / 0.19), core = pow(h, 5.0);
    float3 glow = float3(0.68, 0.8, 0.07) * smoothstep(0.05, 0.5, h) * 8.0 + float3(1.0, 1.0, 0.3) * smoothstep(0.4, 0.85, h) * 9.0;
    glow += float3(1.0, 0.9, 1.0) * core * (26.0 + 80.0 * knots * knots * exp(-1.4 * max(s, 0.0)));
    glow += float3(1.0, 1.0, 0.7) * streak * smoothstep(0.15, 0.5, h) * 20.0;
    return glow * mix(2.2, 1.0, smoothstep(0.0, 0.45, s));              // (narrow at her mouth, and brightest there)
}

static float fire_grain(float2 p) { return fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))); }

#define FIRE_REACH 2.3       // how far a flame thrower's light reaches, in metres
#define FIRE_BURST_REACH 3.4 // the same of a burst's
#define FIRE_SMOKE_ABOARD 0.7                                       // as FIRE_ABOARD, of an explosion's smoke
#define FIRE_SMOKE_OFTEN (FIRE_COLD ? 17.0 : 26.0)                   // how often its wisps' noise has a texel in a metre
#define FIRE_SMOKE_STRIDE 0.9
#define FIRE_SMOKE_THICK (FIRE_COLD ? 3.0 : FIRE_TRAIL ? 5.0 : 7.0)                                        // how much of the light a metre of it takes
constant float3 FIRE_SMOKE_COLOUR = FIRE_TRAIL ? float3(0.27, 0.265, 0.26) : float3(0.026, 0.024, 0.023);    // where light falls on it
#define FIRE_COLD_COLOUR 0.8 // the same of cold smoke, white
#define FIRE_ABOARD 0.16     // how long a set of wisps flies with the gas of a flame thrower or a burst

// The way through a twin's pixel in cells, for each of the camera's depths.
static float3 fire_way(float2 pixel, constant FireView &view, constant Fit &fit) {
    float2 at = game_position(pixel, fit) - 0.5;            // Direct3D's pixel centres
    float2 screen = float2(2.0 * at.x / view.screen.x - 1.0, 1.0 - 2.0 * at.y / view.screen.y);
    return view.right.xyz * screen.x + view.up.xyz * screen.y + view.ahead.xyz;
}

// The depth `seen` along a way, for the burning ground. The scenery's painted depths come in steps,
// which showed in the light on the ground and in the low fire: what is close to the ground is taken to lie on it.
static float fire_floor(float seen, float3 way, constant FireView &view) {
    float ground = -view.from.y / way.y, over = abs(view.from.y + seen * way.y) / view.from.w;
    return ground > 0.0 ? mix(ground, seen, smoothstep(0.75, 1.1, over)) : seen;
}

// Of a fire's pictures only what its box covers on screen is drawn: its outline, in the target's own places (-1 to 1).
vertex Plain vertex_fire(uint id [[vertex_id]], constant float2 *outline [[buffer(0)]]) { return { float4(outline[id], 0.0, 1.0) }; }

// The fire's colour; how much shows through it and how strong its light is there, which has one
// colour (`fragment_fire_over`): small, as they are written and read for many pixels.
struct FirePicture { float4 fire [[color(0)]]; float2 rest [[color(1)]]; float depth [[color(2)]]; };

// The side of the ground's fire frayed by the noise in the flames, so that it moves with them.
static float fire_side(float burns, float frays) { return saturate(burns + 2.4 * frays * burns * (1.0 - burns)); }

// The fire as seen at a pixel (linear light, and in alpha what shows through it), and the light it
// throws on what is seen there. Drawn small, a pixel for each `f.shift.x` of the twin's each way, for
// `fragment_fire_upscale`: the flames are soft, and this is by far the most work. All fires are
// drawn into one texture, each `f.shift.y` down: a pixel's way is hundreds of looks, one after the
// other, so the fires must be on their way at the same time.
fragment FirePicture fragment_fire(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], texture3d<float> heat [[texture(1)]],
                                   texture3d<float> noise [[texture(2)]], texture2d<uint> bodies [[texture(3)]], texture3d<float> where [[texture(4)]],
                                   texture2d<float> map [[texture(5), function_constant(FIRE_GROUND)]], texture3d<float> spill [[texture(6), function_constant(FIRE_GROUND)]],
                                   texture3d<float> flow [[texture(7), function_constant(FIRE_PUFFED)]],
                                   constant FireView &view [[buffer(0)]], constant Fit &fit [[buffer(1)]], constant Fire &f [[buffer(2)]],
                                   const device float4 *lights [[buffer(3)]]) {
    float per = f.shift.x;
    float2 small = floor(in.position.xy) - float2(0.0, f.shift.y);
    float2 pixel = min(floor(small * per + 0.5 * per) + 0.5 + float2(view.right.w, view.up.w), float2(depth.get_width(), depth.get_height()) - 0.5);
    float3 way = fire_way(pixel, view, fit);
    float seen = depth.read(uint2(pixel)) / view.screen.z, metre = view.from.w;
    float3 size = float3(FIRE_LOW);
    FirePicture o;

    // The light on what is seen here.
    bool body = f.shift.z != 0.0 || (bodies.get_width() > 1 && bodies.read(uint2(pixel)).r != 0);
    if (FIRE_GROUND && !body) seen = fire_floor(seen, way, view);
    o.depth = seen;
    float3 place = view.from.xyz + seen * way;
    float3 dx = dfdx(place), dy = dfdy(place);
    float3 facing = cross(dx, dy);
    if (dot(facing, way) > 0.0) facing = -facing;
    bool edge = max(length(dx), length(dy)) > 0.12 * metre * per;
    float3 normal = edge ? float3(0.0) : normalize(facing + 1e-6);
    float lit = 0.0, tile = float(FIRE_LOW.x) / FIRE_ACROSS;
    constexpr sampler over(coord::normalized, filter::linear, address::clamp_to_edge);
    if (FIRE_GROUND && seen < 0.999) {
        float4 light = spill.sample(over, (place / tile * FIRE_SPILL + float3(0.0, 0.5, 0.0)) / float3(spill.get_width(), spill.get_height(), spill.get_depth()));
        lit = body && !edge ? max(dot(normal, light.xyz) + 0.35 * light.w, 0.0) / 1.35 : 0.45 * light.w;
    } else if (seen < 0.999 && !FIRE_PLASMA) {                         // (its light is one of lights.rs)
        for (int i = 0; i < FIRE_LIGHTS; i++) {
            float3 to = (lights[i].xyz - place) / metre;
            float away = dot(to, to);
            float falls = body && !edge ? saturate((dot(normal, to) / sqrt(away + 1e-4) + 0.35) / 1.35) : 0.45;
            // (A flame thrower's is so strong that the coarse slopes would show in it as steps. It reaches
            // far, and ends within the room its picture has.)
            if (FIRE_PUFFED) falls = 0.14 + 0.65 * falls;
            float reach = FIRE_BURST ? FIRE_BURST_REACH : FIRE_REACH, ends = FIRE_PUFFED ? saturate(1.0 - away / (reach * reach)) : 1.0;
            lit += lights[i].w * falls * ends * ends / (away + (FIRE_BURST ? 0.4 : FIRE_JET ? 0.12 : 0.035));
        }
    }
    // Only what the box's room for the light covers on screen is drawn (`Burn::corners`): the light goes
    // to nothing within that, or its end shows as a line.
    float3 room = FIRE_GROUND ? float3(view.low.w * tile, 0.0, view.low.w * tile) : FIRE_PUFFED ? float3(view.low.w * metre, 0.25 * size.y, view.low.w * metre) : size * float3(0.2, 0.25, 0.2);
    float3 first = view.low.xyz - room, last = view.high.xyz + float3(room.x, 0.0, room.z);
    float fade;
    if (FIRE_BODY) {
        // Its lights have no end of their own, as the others' have, so all of their fade is here: by how near the way
        // passes to the room's middle, 1 at the ball that fills the room. Not by the way's length through the room:
        // along a side that is seen edge-on that is nothing at one pixel and all of it at the next.
        float3 half_room = 0.5 * (last - first), from = (view.from.xyz - 0.5 * (first + last)) / half_room, along_it = way / half_room;
        float3 nearest = from - along_it * (dot(from, along_it) / dot(along_it, along_it));
        fade = smoothstep(0.0, 1.0, 1.0 - dot(nearest, nearest));
    } else {
        float3 u = (first - view.from.xyz) / way, v = (last - view.from.xyz) / way;
        float3 into = min(u, v), out_of = max(u, v);
        fade = smoothstep(0.0, 0.3 * size.y, (min3(out_of.x, out_of.y, out_of.z) - max3(into.x, into.y, into.z)) * length(way));
    }
    lit *= view.ahead.w * (FIRE_JET ? 7.0 : FIRE_BURST ? 0.9 : 1.0);
    // Close to the fire no whiter than cloth in it; the ground's falls on the mist over the ground
    // too, which is bright by itself. The fade comes after it, or it is undone where a fire flares up.
    lit /= 1.0 + (FIRE_GROUND ? 0.75 : FIRE_PUFFED ? 0.45 : 0.22) * lit;
    lit *= fade;
    o.rest = float2(1.0, lit);

    // Through the box, as far as what is seen here.
    float3 a = (view.low.xyz - view.from.xyz) / way, b = (view.high.xyz - view.from.xyz) / way;
    float3 low = min(a, b), high = max(a, b);
    float start = max(max(low.x, low.y), max(low.z, 0.0)), end = min(min(high.x, high.y), min(high.z, seen));
    o.fire = float4(0.0);
    if (end <= start) return o;
    float along = length(way), stride = FIRE_BURST ? 0.34 : FIRE_LOOKS > 1 ? 0.3 : 0.22;    // cells: a third of the finest wisps (a burst is thick, and seen from far)
    float t = start + stride / along * fire_grain(small + 17.0 * fract(view.screen.w * 7.13));
    float left = 1.0;
    float3 sum = float3(0.0);
    bool only_smoke = false;
    float3 rise = float3(0.0, view.screen.w, 0.0);
    // The fire's lights as one, for its smoke.
    float4 within = float4(0.0);
    if (FIRE_SMOKE) {
        for (int i = 0; i < FIRE_LIGHTS; i++) within += float4(lights[i].xyz, 1.0) * lights[i].w;
        within.xyz /= max(within.w, 1e-6);
    }
    for (int i = 0; i < 400 && t < end && left > (FIRE_GROUND || FIRE_BURST ? 0.06 : 0.02); i++) {
        float3 p = view.from.xyz + t * way;
        float3 block = clamp(floor(0.5 * p), 0.5 * view.low.xyz, 0.5 * view.high.xyz - 1.0);
        float2 burns = FIRE_GROUND ? map.sample(over, p.xz / (tile * FIRE_FIELD)).rg : float2(1.0);
        // (Beside the tall flames nothing is left of them this high.)
        bool above = FIRE_GROUND && (1.0 - burns.y) * 0.25 * (p.y - 1.5) >= 0.95;
        if (burns.x == 0.0 || above || where.read(uint3(block) % uint3(FIRE_LOW / 2)).r == 0.0) {
            // On to where the way leaves the block, in whole strides: starting anew at its side, all
            // ways would be in step there, and it showed as a line.
            float3 out = (2.0 * block + select(float3(0.0), float3(2.0), way > 0.0) - view.from.xyz) / way;
            t += max(ceil((min(min(out.x, out.y), out.z) - t) * along / stride), 1.0) * stride / along;
            continue;
        }
        // Shorter strides toward a surface, where the fire on it is thin; each seen at its middle.
        // (Smoke alone has no fine wisps and does with longer ones, back to where a flame is met.)
        float now = min(clamp(0.3 * (end - t) * along, 0.07, only_smoke ? FIRE_SMOKE_STRIDE : stride), (end - t) * along), metres = now / metre;
        float middle = t + 0.5 * now / along;
        p = view.from.xyz + middle * way;
        t += now / along + 1e-6;
        // Most of the way near a flame has no gas: one look tells, and saves the others.
        float4 any = fire_look(heat, p / size);
        if (any.r <= 0.03 && (!FIRE_SMOKE || any.b <= 0.03)) continue;
        if (FIRE_SMOKE) {
            bool again = only_smoke && any.r > 0.03 && now > stride;
            only_smoke = any.r <= 0.03;
            if (again) { t -= now / along; continue; }
        }
        // The smoke, which flies slower than flames and is folded for longer: thick and black, a little
        // lighter on its lit side, and lit by the fire in it.
        if (FIRE_SMOKE && any.b > 0.03) {
            float3 flies = fire_flow(flow, p) / metre;
            flies *= min(1.0, 2.0 / (length(flies) + 1e-3));
            float turn = fract(view.screen.w / FIRE_SMOKE_ABOARD), other = fract(turn + 0.5);
            float3 here = (FIRE_TRAIL ? p : p - f.head.xyz) / metre;
            float3 one = (here - flies * (turn - 0.5) * FIRE_SMOKE_ABOARD) * FIRE_SMOKE_OFTEN, two = (here - flies * (other - 0.5) * FIRE_SMOKE_ABOARD) * FIRE_SMOKE_OFTEN + 11.0;
            float4 curls = 1.25 * mix(noise.sample(fire_tile, (one + f.shift.w) / 32.0), noise.sample(fire_tile, (two + f.shift.w) / 32.0), abs(2.0 * turn - 1.0));
            float3 at = p + (FIRE_COLD ? 2.4 : 1.6) * curls.xyz;
            float2 found = fire_look(heat, at / size).ba;
            // Thin toward the box's sides, so none ends along a line.
            float3 to_side = min(at, size - at);
            float thick = found.x * smoothstep(0.0, 7.0, min3(to_side.x, to_side.z, size.y - at.y));
            thick = saturate((thick + (FIRE_COLD ? 0.3 : 0.45) * curls.w * (1.0 - 0.5 * thick) - (FIRE_TRAIL || FIRE_COLD ? 0.0 : 0.55 * (1.0 - f.step.w))) * 1.25 - 0.1) * smoothstep(0.0, 0.12, thick);
            // (Pale and thin, it broke into crumbs that way: it only gets clearer.)
            if (FIRE_TRAIL || FIRE_COLD) thick *= f.step.w;
            if (thick > 0.0) {
                float3 light = (FIRE_COLD ? FIRE_COLD_COLOUR * f.colour.rgb : FIRE_SMOKE_COLOUR) * (1.0 - (FIRE_COLD ? 0.92 : 0.95) * found.y) * saturate(0.75 + (FIRE_COLD ? 0.5 : 1.1) * curls.w);
                // (The fire's reaches only what no smoke hides from it.)
                if (within.w > 1e-3) {
                    float3 to = (within.xyz - p) / metre;
                    light += (FIRE_TRAIL ? min(9.0 * within.w / (dot(to, to) + 0.06), 0.8) : min(1.1 * within.w / (dot(to, to) + 0.3), 0.35)) * exp(-3.0 * fire_look(heat, (at + 3.5 * normalize(to + 1e-4)) / size).b) * float3(1.0, 0.36, 0.09);
                }
                float share = 1.0 - exp(-FIRE_SMOKE_THICK * thick * metres * saturate((end - middle) * along / 1.2));
                sum += left * share * light;
                left *= 1.0 - share;
            }
        }
        if (any.r <= 0.03) continue;
        // The flames in it, on the coarser grids with more looks: a wisp is as wide as its cells, and
        // with one look for each stride fell into dots on their larger pixels.
        metres /= FIRE_LOOKS;
        for (int look = 0; look < FIRE_LOOKS; look++) {
            float where_in = middle + ((float(look) + 0.5) / FIRE_LOOKS - 0.5) * now / along;
            p = view.from.xyz + where_in * way;
            // Finer than the grid: the gas folded and frayed by whirls that rise with it.
            float3 world = (p + f.origin.xyz) / metre;
            // (One look for both: the noise's last field is twice as fine as the others.)
            float4 folds;
            if (FIRE_GROUND) {
                // At the floor the gas hardly rises yet: there the folds only change slowly, or the
                // low fire boils.
                float3 still = world * float3(62.0, 24.0, 62.0);
                float rises = smoothstep(2.0, 3.0, p.y);      // (short: two looks within)
                folds = rises < 1.0 ? noise.sample(fire_tile, (FIRE_SLANT * (FIRE_DETAIL * (still - 8.0 * rise)) + f.shift.w) / 32.0) : float4(0.0);
                if (rises > 0.0) folds = mix(folds, noise.sample(fire_tile, (FIRE_SLANT * (FIRE_DETAIL * (still - 48.0 * rise)) + f.shift.w) / 32.0), rises);
            } else if (FIRE_PUFFED && !FIRE_REMAINS) {
                // Carried along with the gas, which flies too fast for wisps that stand in the air: for
                // a moment each, one set coming as the other goes.
                float3 flies = fire_flow(flow, p) / metre;
                float turn = fract(view.screen.w / FIRE_ABOARD), other = fract(turn + 0.5);
                // Drawn out along its way, as what flies fast is (seen from the muzzle, where all of it comes from).
                // (Plasma's by the jet's own way: by the torn gas's, its streaks were wool.)
                if (FIRE_PLASMA) flies = dot(flies, f.colour.xyz) * f.colour.xyz;
                float3 ahead = FIRE_PLASMA ? f.colour.xyz : flies / (length(flies) + 0.3), here = (FIRE_TRAIL ? p : p - f.head.xyz) / metre;
                // (Plasma's are streaks all along it.)
                if (!FIRE_TRAIL) here -= (FIRE_BURST ? 0.35 : FIRE_PLASMA ? 0.94 : 0.62) * ahead * dot(ahead, here);
                float left_of = FIRE_PLASMA ? 0.06 : 0.38;
                float3 one = (here - left_of * flies * (turn - 0.5) * FIRE_ABOARD) * 78.0, two = (here - left_of * flies * (other - 0.5) * FIRE_ABOARD) * 78.0 + 11.0;
                folds = mix(noise.sample(fire_tile, (FIRE_DETAIL * one + f.shift.w) / 32.0), noise.sample(fire_tile, (FIRE_DETAIL * two + f.shift.w) / 32.0), abs(2.0 * turn - 1.0));
                folds *= 1.25;                                      // (two mixed are weaker than one)
            } else folds = noise.sample(fire_tile, (FIRE_DETAIL * (world * (FIRE_REMAINS ? float3(104.0, 34.0, 104.0) : float3(80.0, 48.0, 80.0)) - 72.0 * rise) + f.shift.w) / 32.0);
            float2 gas = fire_look(heat, (p + (FIRE_REMAINS ? float3(0.75, 1.5, 0.75) : float3(1.1)) * folds.xyz) / size).rg;
            // Toward the sides of the burning ground the flames get lower, and at them thinner, to nothing.
            if (FIRE_GROUND) gas.r = max(gas.r - (1.0 - burns.x) * 0.5 - (1.0 - burns.y) * 0.25 * max(p.y - 1.5, 0.0), 0.0);
            if (gas.r <= 0.02) continue;
            if (FIRE_PLASMA) {
                float h = saturate(gas.r * (1.0 + 0.7 * folds.w)), to_end = (end - where_in) * along;
                float streak = pow(saturate(1.0 - 3.0 * abs(folds.w)), 3.0);
                float3 glow = plasma_glow(h, dot(p - f.head.xyz, f.colour.xyz) / metre, streak) * saturate(to_end / 0.6);
                // Where it strikes a body it flares up.
                if (body && end == seen) glow *= 1.0 + 1.6 * exp(-to_end / (0.05 * metre));
                sum += left * glow * metres;
                continue;
            }
            float side = FIRE_GROUND ? fire_side(burns.x, folds.w) : 1.0;
            float h = saturate(gas.r + (FIRE_REMAINS ? 0.3 : FIRE_BURST ? 0.46 : FIRE_JET ? 0.36 : 0.24) * folds.w * (1.0 - 0.6 * gas.r) * smoothstep(0.0, 0.12, gas.r));
            // The end of the way into a surface fades in, so nothing is cut off along a line.
            float soft = saturate((end - where_in) * along / 1.2);
            float flame = smoothstep(0.10, 0.42, h) * soft * side;
            // Young flame is thin and clear; soot makes it glow. A trace of blue at its root.
            float3 glow = fire_glow(smoothstep(FIRE_GROUND ? 0.0 : 0.10, FIRE_GROUND ? 0.72 : FIRE_REMAINS ? 0.92 : 0.82, h)) * flame * (0.05 + 0.95 * gas.g) * (FIRE_JET ? 60.0 : FIRE_REMAINS ? 90.0 : FIRE_BURST ? 12.0 + 52.0 * h * h : 54.0);
            glow += float3(0.05, 0.16, 0.5) * flame * (1.0 - gas.g) * (FIRE_GROUND || FIRE_BURST ? 0.1 : 0.4);
            float dim = flame * gas.g * (FIRE_GROUND ? 4.0 : 8.0) + smoothstep(0.0, 0.10, h) * (1.0 - smoothstep(0.10, 0.3, h)) * gas.g * (FIRE_REMAINS ? 0.4 : 1.1) * soft;
            sum += left * glow * metres;
            left *= exp(-dim * metres);
        }
    }
    // The ground itself glows evenly under the flames, so no burning square has a gap.
    if (FIRE_GROUND && !body && place.y < 1.0) {
        float film = map.sample(over, place.xz / (tile * FIRE_FIELD)).r;
        if (film > 0.0) {
            float3 world = place / metre;
            float flicker = noise.sample(fire_tile, FIRE_SLANT * (world * 23.0 - 4.0 * rise) / 32.0).x + 0.6 * noise.sample(fire_tile, FIRE_SLANT * (world * 57.0 - 7.0 * rise) / 32.0).w;
            film = fire_side(film, 0.6 * flicker);
            sum += left * film * fire_glow(0.62 + 0.28 * flicker) * 2.2;
            left *= 1.0 - 0.45 * film;
        }
    }
    o.fire = float4(sum, 0.0);
    o.rest.x = left;
    return o;
}

// The small picture at the twin's size: from the four small pixels around, those at the depth seen
// here, so that a fire behind or before an edge ends at it. `own.z` 1: on a body drawn after the fire
// (`Renderer::own_fire`), into a picture as large as the twin, this fire's from `own.xy` on; added to
// other fires', so what shows through is kept as a logarithm.
struct FireScaled { float4 fire [[color(0)]]; float2 rest [[color(1)]]; };
static FireScaled fire_scaled(float2 place, bool on_body, depth2d<float> depth, texture2d<float> fire, texture2d<float> rest,
                              texture2d<float> depths, texture2d<uint> bodies, constant FireView &view, constant float4 &from_small, constant Fit &fit) {
    float per = from_small.x;                                           // y: how far down this fire's is; zw its size
    float2 pixel = place + float2(view.right.w, view.up.w);
    float seen = depth.read(uint2(pixel)) / view.screen.z;
    if (FIRE_GROUND && !on_body && !(bodies.get_width() > 1 && bodies.read(uint2(pixel)).r != 0)) seen = fire_floor(seen, fire_way(pixel, view, fit), view);
    float cell = 1.0 / length(view.ahead.xyz);                          // a cell's depth
    // All that lies behind the fire's box is behind the same flames: only depths in it are told apart
    // (the scenery's come in steps, and showed in the flames before them).
    float behind = dot(select(view.low.xyz, view.high.xyz, view.ahead.xyz > 0.0) - view.from.xyz, view.ahead.xyz) * cell * cell;
    seen = min(seen, behind);
    float2 at = place / per - 0.5, from = floor(at), w = at - from;
    int2 last = int2(from_small.zw) - 1;
    uint2 down = uint2(0, uint(from_small.y));
    // Nearly everywhere all four are at that depth: then the sampler mixes them.
    constexpr sampler mixing(coord::pixel, filter::linear, address::clamp_to_edge), each(coord::pixel, filter::nearest, address::clamp_to_edge);
    if (all(from >= 0.0) && all(int2(from) < last)) {
        float2 middle = from + 1.0 + float2(down);
        float4 gaps = abs(min(depths.gather(each, middle), behind) - seen);
        if (all(gaps < 1.5 * cell)) return { fire.sample(mixing, middle - 0.5 + w), rest.sample(mixing, middle - 0.5 + w).rg };
    }
    FireScaled o = { float4(0.0), float2(0.0) };
    float all = 0.0, least = 1e9;
    uint2 nearest = uint2(0);
    for (int i = 0; i < 4; i++) {
        int2 c = int2(i & 1, i >> 1);
        uint2 p = uint2(clamp(int2(from) + c, int2(0), last)) + down;
        float gap = abs(min(depths.read(p).r, behind) - seen);
        if (gap < least) { least = gap; nearest = p; }
        float share = (c.x == 0 ? 1.0 - w.x : w.x) * (c.y == 0 ? 1.0 - w.y : w.y) * (1.0 - smoothstep(1.5 * cell, 4.0 * cell, gap));
        if (share <= 0.0) continue;
        o.fire += share * fire.read(p);
        o.rest += share * rest.read(p).rg;
        all += share;
    }
    if (all < 0.02) return { fire.read(nearest), rest.read(nearest).rg };
    o.fire /= all;
    o.rest /= all;
    return o;
}

fragment FireScaled fragment_fire_upscale(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], texture2d<float> fire [[texture(1)]],
                                          texture2d<float> rest [[texture(2)]], texture2d<float> depths [[texture(3)]],
                                          texture2d<uint> bodies [[texture(4), function_constant(FIRE_GROUND)]],
                                          constant FireView &view [[buffer(0)]], constant float4 &from_small [[buffer(1)]], constant Fit &fit [[buffer(2)]],
                                          constant float4 &own [[buffer(3)]]) {
    FireScaled o = fire_scaled(in.position.xy - own.xy, own.z != 0.0, depth, fire, rest, depths, bodies, view, from_small, fit);
    if (own.z != 0.0) o.rest.x = -log(max(o.rest.x, 1e-4));
    return o;
}

// The fire over what is `behind` it (gamma-encoded): added in linear light, with a soft shoulder, so
// its heart goes to yellow-white and never to a flat colour. `through`: how much shows through it,
// and its light there.
static float3 fire_laid(float3 behind, float3 glow, float2 through) {
    float3 base = pow(behind, 2.2), lit = through.y * float3(1.0, 0.40, 0.11);
    // What is dark takes a little of the light too: black cloth is not black in it.
    base = base + (base + 0.006) * lit;
    float3 out = 1.0 - (1.0 - saturate(base * through.x)) * exp(-glow);
    return pow(out, 1.0 / 2.2);
}
// The fire over the twin (its next draw where the game drew the flame).
fragment float4 fragment_fire_over(Plain in [[stage_in]], float4 behind [[color(0)]], texture2d<float> fire [[texture(0)]],
                                   texture2d<float> rest [[texture(1)]], constant float4 &first [[buffer(0)]]) {
    uint2 p = uint2(in.position.xy - first.xy);
    return float4(fire_laid(behind.rgb, fire.read(p).rgb, rest.read(p).rg), behind.a);
}
