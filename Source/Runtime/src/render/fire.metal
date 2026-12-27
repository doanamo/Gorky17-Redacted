
// --- Volumetric fire (render/fire.rs, render/renderer/fire.rs; Runtime/Fire.md) ---
// A burning body's fire is a fluid in a box that stands in the world: the air's flow and pressure on
// a grid of FIRE_LOW cells, the hot gas on one twice as fine each way. All lengths below are the
// flow's cells unless said otherwise, all times seconds.
// (The renderer puts its size before this source, by the quality chosen, and FIRE_DETAIL, how fine it
// is next to the finest: the wisps finer than the grid go by the cells. FIRE_LOOKS: fragment_fire.)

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
    fuel[n] = 0;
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
    int3 low = max((first - 6 + 256) / 2 - 128, 0), high = min((first + int3(7, 7, 3) + 6 + 256) / 2 - 128, blocks - 1);
    bool hot = false;
    for (int z = low.z; z <= high.z && !hot; z += 2) for (int y = low.y; y <= high.y && !hot; y += 2) for (int x = low.x; x <= high.x && !hot; x += 2)
        hot = where.read(uint3(x, y, z)).r != 0.0;
    uint was = left[id];
    left[id] = hot ? 2 : was > 0 ? was - 1 : 0;
    if (hot || was > 0) atomic_store_explicit(&work[3 + atomic_fetch_add_explicit(&work[0], 1, memory_order_relaxed)], hot ? id : id | FIRE_REST, memory_order_relaxed);
}

// Which tiles a step works out: with fuel, or with hot gas so near that a step can carry it in, and
// for two steps more, so that neither of the two grids the steps go between keeps old gas.
kernel void fire_tiles(texture3d<float> where [[texture(0)]], device uint *tiles [[buffer(0)]], device atomic_uint *work [[buffer(1)]],
                       constant int4 &shift [[buffer(2)]], uint id [[thread_position_in_grid]]) {
    int3 first = int3(fire_tile_cell(id, uint3(0))) + 2 * shift.xyz, blocks = FIRE_LOW / 2;
    // `where` reaches a block further than the gas; with FIRE_REACH cells more no gas is fast enough.
    int3 low = max((first - FIRE_REACH + 256) / 4 - 64, 0), high = min((first + int3(7, 7, 3) + FIRE_REACH + 256) / 4 - 64, blocks - 1);
    bool hot = tiles[id] != 0;
    for (int z = low.z; z <= high.z && !hot; z++) for (int y = low.y; y <= high.y && !hot; y++) for (int x = low.x; x <= high.x && !hot; x++)
        hot = where.read(uint3(x, y, z)).r != 0.0;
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
        int3 c = near + int3(x, y, z);
        if (any(c < 0) || any(c >= size)) continue;
        float w = p.w * saturate(1.5 - length(float3(c) + 0.5 - p.xyz));
        if (w <= 0.0) continue;
        atomic_fetch_add_explicit(&fuel[(c.z * size.y + c.y) * size.x + c.x], uint(w * 1340.0), memory_order_relaxed);
        atomic_store_explicit(&tiles[fire_tile_of(c)], 1, memory_order_relaxed);
    }
}

kernel void fire_curl(texture3d<float> flow [[texture(0)]], texture3d<float, access::write> curl [[texture(1)]],
                      const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_air_cell(work[3 + tile.x], in_tile).id;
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
                      constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    FireAir air = fire_air_cell(work[3 + tile.x], in_tile);
    uint3 id = air.id;
    if (air.rests) { out.write(float4(0.0), id); return; }
    float dt = f.step.x, metre = f.step.y;
    float3 size = float3(FIRE_LOW), p = float3(id) + 0.5, q = p + f.shift.xyz;
    float3 v = fire_flow(flow, q - dt * fire_flow(flow, q));
    float hot = heat.sample(fire_box, q / size).r;
    v.y += dt * FIRE_RISE * metre * hot;
    float4 turning = curl.sample(fire_box, q / size);
    if (turning.w > 0.4) {
        float3 e = float3(1.0, 0.0, 0.0);
        float3 toward = float3(curl.sample(fire_box, (q + e.xyy) / size).w - curl.sample(fire_box, (q - e.xyy) / size).w,
                               curl.sample(fire_box, (q + e.yxy) / size).w - curl.sample(fire_box, (q - e.yxy) / size).w,
                               curl.sample(fire_box, (q + e.yyx) / size).w - curl.sample(fire_box, (q - e.yyx) / size).w);
        v += dt * FIRE_CURL * cross(toward / (length(toward) + 1e-3), turning.xyz);
    }
    // Two sizes of stirring, fixed in the world and drifting up: by the heat, and a breath of the
    // larger everywhere.
    float3 world = (p + f.origin.xyz) / metre;
    float3 stir = fire_noise_flow(noise, world * 11.0 - float3(0.0, 9.0 * f.step.z, 0.0) + f.shift.w);
    if (hot > 0.02) stir += 0.6 * fire_noise_flow(noise, world * 26.0 - float3(3.0 * f.step.z, 24.0 * f.step.z, 0.0) + f.shift.w);
    v += dt * metre * stir * FIRE_STIR * (0.05 + smoothstep(0.02, 0.5, hot));
    v *= exp(-dt * mix(2.2, 0.7, saturate(hot * 2.0)));
    // Calm at the box's sides, so nothing is thrown back from them.
    float3 side = min(p, size - p);
    v *= smoothstep(0.0, 4.0, min(side.x, side.z)) * smoothstep(0.0, 3.0, side.y);
    v = clamp(v, -8.0 * metre, 8.0 * metre);
    out.write(float4(v, 0.0), id);
}

// What flows out of each cell, less what burning gas swells by.
kernel void fire_spread(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    FireAir air = fire_air_cell(work[3 + tile.x], in_tile);
    uint3 id = air.id;
    if (air.rests) { out.write(float4(0.0), id); return; }
    int3 p = int3(id), last = FIRE_LOW - 1;
    float d = 0.5 * (flow.read(uint3(min(p + int3(1, 0, 0), last))).x - flow.read(uint3(max(p - int3(1, 0, 0), 0))).x
                   + flow.read(uint3(min(p + int3(0, 1, 0), last))).y - flow.read(uint3(max(p - int3(0, 1, 0), 0))).y
                   + flow.read(uint3(min(p + int3(0, 0, 1), last))).z - flow.read(uint3(max(p - int3(0, 0, 1), 0))).z);
    float2 hot = heat.sample(fire_box, (float3(id) + 0.5 + f.shift.xyz) / float3(FIRE_LOW)).rg;
    out.write(float4(d - 2.5 * smoothstep(0.5, 1.0, hot.r) * (1.0 - hot.g)), id);
}

// The pressure that makes the flow keep its volume is found on a grid half as fine each way, which
// far fewer rounds even out, and only finished on the flow's: `fire_half` gives it what flows out
// (a cell twice as wide counts four times), `fire_lift` brings its pressure back.
kernel void fire_half(texture3d<float> spread [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    out.write(4.0 * spread.sample(fire_box, (2.0 * float3(id) + 1.0) / float3(FIRE_LOW)), id);
}
kernel void fire_lift(texture3d<float> pressure [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], texture3d<float, access::write> other [[texture(2)]],
                      uint3 id [[thread_position_in_grid]]) {
    float4 there = pressure.sample(fire_box, (float3(id) + 0.5) / float3(FIRE_LOW));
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
    // Open on all sides: no pressure outside, and none yet in a new fire.
    for (int i = 0; i < 6 && move.w == 0.0; i++) {
        int3 n = p + around[i];
        if (moved) sum += pressure.sample(fire_box, (float3(n) + 0.5 + move.xyz) / float3(size)).r;
        else if (all(n >= 0) && all(n < size)) sum += pressure.read(uint3(n)).r;
    }
    out.write(float4((sum - spread.read(id).r) / 6.0), id);
}

// A round of it on the flow's grid.
kernel void fire_finish(texture3d<float> pressure [[texture(0)]], texture3d<float> spread [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_air_cell(work[3 + tile.x], in_tile).id;
    float sum = 0.0;
    if (id.x + 1 < uint(FIRE_LOW.x)) sum += pressure.read(id + uint3(1, 0, 0)).r;
    if (id.x > 0) sum += pressure.read(id - uint3(1, 0, 0)).r;
    if (id.y + 1 < uint(FIRE_LOW.y)) sum += pressure.read(id + uint3(0, 1, 0)).r;
    if (id.y > 0) sum += pressure.read(id - uint3(0, 1, 0)).r;
    if (id.z + 1 < uint(FIRE_LOW.z)) sum += pressure.read(id + uint3(0, 0, 1)).r;
    if (id.z > 0) sum += pressure.read(id - uint3(0, 0, 1)).r;
    out.write(float4((sum - spread.read(id).r) / 6.0), id);
}

kernel void fire_settle(texture3d<float> flow [[texture(0)]], texture3d<float> pressure [[texture(1)]], texture3d<float, access::write> out [[texture(2)]],
                        const device uint *work [[buffer(2)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    FireAir air = fire_air_cell(work[3 + tile.x], in_tile);
    uint3 id = air.id;
    if (air.rests) { out.write(float4(0.0), id); return; }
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
    if (hot <= 0.03) return 2.0 * v;
    float3 world = (0.5 * p + f.origin.xyz) / f.step.y;
    float3 fine = fire_noise_flow(noise, FIRE_DETAIL * (world * 58.0 - float3(0.0, 62.0 * f.step.z, 0.0)) + f.shift.w);
    return 2.0 * (v + f.step.y * 0.42 * fine * smoothstep(0.03, 0.4, hot));
}

// The gas carried by the flow (its heat; its soot, 0 where it has just caught fire): first there...
kernel void fire_carry(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> noise [[texture(2)]],
                       texture3d<float, access::write> out [[texture(3)]], constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]],
                       uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_tile_cell(work[3 + tile.x], in_tile);
    float3 size = float3(FIRE_LOW * 2), p = float3(id) + 0.5, q = p + 2.0 * f.shift.xyz;
    float3 v = fire_fine_flow(flow, noise, f, p, heat.sample(fire_box, q / size).r);
    out.write(heat.sample(fire_box, (q - f.step.x * v) / size), id);
}

// ... then with half of what going there and back again loses given back (MacCormack), no further
// than the values it came from; burning, cooling and new fire.
kernel void fire_burn(texture3d<float> flow [[texture(0)]], texture3d<float> heat [[texture(1)]], texture3d<float> noise [[texture(2)]],
                      texture3d<float> carried [[texture(3)]], texture3d<float, access::write> out [[texture(4)]],
                      constant Fire &f [[buffer(0)]], device uint *fuel [[buffer(1)]], const device uint *work [[buffer(2)]],
                      constant int4 &shift [[buffer(3)]], uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_tile_cell(work[3 + tile.x], in_tile);
    float dt = f.step.x;
    int3 whole = FIRE_LOW * 2;
    float3 size = float3(whole), p = float3(id) + 0.5, q = p + 2.0 * f.shift.xyz;
    float2 gas = carried.read(id).rg;
    if (gas.r > 0.004) {
        float2 was = heat.sample(fire_box, q / size).rg;
        float3 v = fire_fine_flow(flow, noise, f, p, was.r);
        float2 back = carried.sample(fire_box, (p + dt * v) / size).rg;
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
    uint cell = (id.z * whole.y + id.y) * whole.x + id.x;
    float burning = saturate(float(fuel[cell]) / 1024.0) * f.step.w;
    if (shift.w != 0) fuel[cell] = 0;                                   // the frame's last step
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

// The gas halfway through the step, for the picture between two: each state looked up where the flow
// had or will have what is here, so that flames move on instead of fading into one another. It goes
// into the grid the gas was carried in, which is free until the next step.
kernel void fire_halfway(texture3d<float> flow [[texture(0)]], texture3d<float> old [[texture(1)]], texture3d<float> heat [[texture(2)]],
                         texture3d<float, access::write> out [[texture(3)]], constant Fire &f [[buffer(0)]], const device uint *work [[buffer(2)]],
                         uint3 tile [[threadgroup_position_in_grid]], uint3 in_tile [[thread_position_in_threadgroup]]) {
    uint3 id = fire_tile_cell(work[3 + tile.x], in_tile);
    float3 size = float3(FIRE_LOW * 2), p = float3(id) + 0.5;
    float3 half_way = f.step.x * fire_flow(flow, 0.5 * p);               // half a step's, in fine cells
    float2 before = old.sample(fire_box, (p + 2.0 * f.shift.xyz - half_way) / size).rg, after = heat.sample(fire_box, (p + half_way) / size).rg;
    out.write(float4(0.5 * (before + after), 0.0, 0.0), id);
}

// The fire's light: the box in 2 x 3 x 2 parts, each a light at its middle (by how much burns where)
// as strong as what burns in it. xyz in cells, w the strength; eased, as the eye does not see single
// steps. First a layer of a part for each thread (behind the lights in their buffer)...
#define FIRE_LIGHTS 12
#define FIRE_LAYERS 12
kernel void fire_glow_layers(texture3d<float> heat [[texture(0)]], texture3d<float> where [[texture(1)]], device float4 *lights [[buffer(0)]],
                             uint id [[thread_position_in_grid]]) {
    int light = int(id) / FIRE_LAYERS, z = int(id) % FIRE_LAYERS;
    int3 part = int3(light % 2, light / 2 % 3, light / 6), count = int3(12, 11, FIRE_LAYERS);
    float3 first = float3(part) * float3(FIRE_LOW) / float3(2, 3, 2), across = float3(FIRE_LOW) / float3(2, 3, 2) / float3(count);
    float4 sum = float4(0.0);
    for (int y = 0; y < count.y; y++) for (int x = 0; x < count.x; x++) {
        float3 at = first + (float3(x, y, z) + 0.5) * across;
        if (where.read(uint3(at) / 2).r == 0.0) continue;
        float2 gas = heat.sample(fire_box, at / float3(FIRE_LOW)).rg;
        sum += gas.r * gas.r * gas.r * gas.g * float4(at, 1.0);
    }
    lights[FIRE_LIGHTS + id] = sum * across.x * across.y * across.z;
}

// ... then together.
kernel void fire_light(device float4 *lights [[buffer(0)]], constant Fire &f [[buffer(1)]], uint id [[thread_position_in_grid]]) {
    float4 sum = float4(0.0);
    for (int i = 0; i < FIRE_LAYERS; i++) sum += lights[FIRE_LIGHTS + id * FIRE_LAYERS + i];
    float metre = f.step.y;
    float4 now = float4(sum.xyz / max(sum.w, 1e-4), sum.w / (metre * metre * metre));      // cubic metres
    float4 before = lights[id] - float4(f.shift.xyz, 0.0);
    float share = f.origin.w > 0.0 || before.w <= 1e-7 ? 1.0 : 1.0 - exp(-f.step.x / 0.035);
    lights[FIRE_LIGHTS + FIRE_LIGHTS * FIRE_LAYERS + id] = f.origin.w > 0.0 || before.w <= 1e-7 ? float4(now.xyz, 0.0) : before;   // for the pictures between
    lights[id] = now.w <= 1e-7 ? float4(before.xyz, before.w * (1.0 - share)) : mix(before, now, share);
}

// Where there is hot gas, in blocks of 2 cells a side: first the blocks with any in them...
// (`before`: the box's move with the last step; w 1: also where gas was before it.)
kernel void fire_find(texture3d<float> heat [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], texture3d<float> old [[texture(2)]],
                      constant float4 &before [[buffer(0)]], uint3 id [[thread_position_in_grid]]) {
    float most = 0.0;
    // Between the fine cells, each look the middle of eight of them.
    for (int i = 0; i < 8; i++) most = max(most, heat.sample(fire_box, (float3(id) * 2.0 + 0.5 + float3(i & 1, i >> 1 & 1, i >> 2)) / float3(FIRE_LOW)).r);
    for (int i = 0; i < 8 && before.w > 0.0 && most <= 0.002; i++) most = max(most, old.sample(fire_box, (float3(id) * 2.0 + 0.5 + float3(i & 1, i >> 1 & 1, i >> 2) + before.xyz) / float3(FIRE_LOW)).r);
    out.write(float4(most > 0.002), id);
}

// ... then with the blocks around them: elsewhere a picture's way through the box goes in long
// strides and misses nothing.
kernel void fire_where(texture3d<float> found [[texture(0)]], texture3d<float, access::write> out [[texture(1)]], uint3 id [[thread_position_in_grid]]) {
    bool any_near = false;
    for (int i = 0; i < 27 && !any_near; i++) {
        int3 p = int3(id) + int3(i % 3, i / 3 % 3, i / 9) - 1;
        any_near = all(p >= 0) && all(p < FIRE_LOW / 2) && found.read(uint3(p)).r != 0.0;
    }
    out.write(float4(any_near), id);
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

// The fire's colour; how much shows through it and how strong its light is there, which has one
// colour (`fragment_fire_over`): small, as they are written and read for many pixels.
struct FirePicture { float4 fire [[color(0)]]; float2 rest [[color(1)]]; float depth [[color(2)]]; };

// The fire as seen at a pixel (linear light, and in alpha what shows through it), and the light it
// throws on what is seen there. Drawn small, a pixel for each `f.shift.x` of the twin's each way, for
// `fragment_fire_upscale`: the flames are soft, and this is by far the most work. All fires are
// drawn into one texture, each `f.shift.y` down: a pixel's way is hundreds of looks, one after the
// other, so the fires must be on their way at the same time.
fragment FirePicture fragment_fire(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]], texture3d<float> heat [[texture(1)]],
                                   texture3d<float> noise [[texture(2)]], texture2d<uint> bodies [[texture(3)]], texture3d<float> where [[texture(4)]],
                                   constant FireView &view [[buffer(0)]], constant Fit &fit [[buffer(1)]], constant Fire &f [[buffer(2)]],
                                   const device float4 *lights [[buffer(3)]]) {
    float per = f.shift.x;
    float2 small = floor(in.position.xy) - float2(0.0, f.shift.y);
    float2 pixel = min(floor(small * per + 0.5 * per) + 0.5 + float2(view.right.w, view.up.w), float2(depth.get_width(), depth.get_height()) - 0.5);
    float2 at = game_position(pixel, fit) - 0.5;            // Direct3D's pixel centres
    float2 screen = float2(2.0 * at.x / view.screen.x - 1.0, 1.0 - 2.0 * at.y / view.screen.y);
    float3 way = view.right.xyz * screen.x + view.up.xyz * screen.y + view.ahead.xyz;
    float seen = DEPTH_READ(uint2(pixel), 0) / view.screen.z, metre = view.from.w;
    float3 size = float3(FIRE_LOW);
    FirePicture o;
    o.depth = seen;

    // The light on what is seen here.
    float3 place = view.from.xyz + seen * way;
    float3 dx = dfdx(place), dy = dfdy(place);
    float3 facing = cross(dx, dy);
    if (dot(facing, way) > 0.0) facing = -facing;
    bool body = bodies.get_width() > 1 && bodies.read(uint2(pixel)).r != 0;
    bool edge = max(length(dx), length(dy)) > 0.12 * metre * per;
    float3 normal = edge ? float3(0.0) : normalize(facing + 1e-6);
    float lit = 0.0;
    if (seen < 0.999) {
        for (int i = 0; i < FIRE_LIGHTS; i++) {
            float4 light = mix(lights[FIRE_LIGHTS + FIRE_LIGHTS * FIRE_LAYERS + i], lights[i], f.shift.z);
            float3 to = (light.xyz - place) / metre;
            float away = dot(to, to);
            float falls = body && !edge ? saturate((dot(normal, to) / sqrt(away + 1e-4) + 0.35) / 1.35) : 0.45;
            lit += light.w * falls / (away + 0.035);
        }
    }
    lit *= view.ahead.w;
    lit /= 1.0 + 0.22 * lit;                                            // close to the fire no whiter than cloth in it
    o.rest = float2(1.0, lit);

    // Through the box, as far as what is seen here.
    float3 a = -view.from.xyz / way, b = (size - view.from.xyz) / way;
    float3 low = min(a, b), high = max(a, b);
    float start = max(max(low.x, low.y), max(low.z, 0.0)), end = min(min(high.x, high.y), min(high.z, seen));
    o.fire = float4(0.0);
    if (end <= start) return o;
    float along = length(way), stride = 0.22;                           // cells: a third of the finest wisps
    float t = start + stride / along * fire_grain(small + 17.0 * fract(view.screen.w * 7.13));
    float left = 1.0;
    float3 sum = float3(0.0);
    float3 rise = float3(0.0, view.screen.w, 0.0);
    for (int i = 0; i < 400 && t < end && left > 0.02; i++) {
        float3 p = view.from.xyz + t * way;
        float3 block = clamp(floor(0.5 * p), float3(0.0), 0.5 * size - 1.0);
        if (where.read(uint3(block)).r == 0.0) {
            // On to where the way leaves the block, in whole strides: starting anew at its side, all
            // ways would be in step there, and it showed as a line.
            float3 out = (2.0 * block + select(float3(0.0), float3(2.0), way > 0.0) - view.from.xyz) / way;
            t += max(ceil((min(min(out.x, out.y), out.z) - t) * along / stride), 1.0) * stride / along;
            continue;
        }
        // Shorter strides toward a surface, where the fire on it is thin; each seen at its middle.
        float now = min(clamp(0.3 * (end - t) * along, 0.07, stride), (end - t) * along), metres = now / metre;
        float middle = t + 0.5 * now / along;
        p = view.from.xyz + middle * way;
        t += now / along + 1e-6;
        // Most of the way near a flame has no gas: one look tells, and saves the others.
        if (heat.sample(fire_box, p / size).r <= 0.0) continue;
        // The flames in it, on the coarser grids with more looks: a wisp is as wide as its cells, and
        // with one look for each stride fell into dots on their larger pixels.
        metres /= FIRE_LOOKS;
        for (int look = 0; look < FIRE_LOOKS; look++) {
            float where_in = middle + ((float(look) + 0.5) / FIRE_LOOKS - 0.5) * now / along;
            p = view.from.xyz + where_in * way;
            // Finer than the grid: the gas folded and frayed by whirls that rise with it.
            float3 world = (p + f.origin.xyz) / metre;
            float3 fold = noise.sample(fire_tile, (FIRE_DETAIL * (world * float3(80.0, 48.0, 80.0) - rise * 72.0) + f.shift.w) / 32.0).xyz;
            float2 gas = heat.sample(fire_box, (p + 1.1 * fold) / size).rg;
            float fray = noise.sample(fire_tile, (FIRE_DETAIL * (world * float3(125.0, 60.0, 125.0) - rise * 105.0) + f.shift.w) / 32.0).x;
            float h = saturate(gas.r + 0.24 * fray * (1.0 - 0.6 * gas.r) * smoothstep(0.0, 0.12, gas.r));
            // The end of the way into a surface fades in, so nothing is cut off along a line.
            float soft = saturate((end - where_in) * along / 1.2);
            float flame = smoothstep(0.10, 0.42, h) * soft;
            // Young flame is thin and clear; soot makes it glow. A trace of blue at its root.
            float3 glow = fire_glow(smoothstep(0.10, 0.82, h)) * flame * (0.05 + 0.95 * gas.g) * 54.0;
            glow += float3(0.05, 0.16, 0.5) * flame * (1.0 - gas.g) * 0.4;
            float dim = flame * gas.g * 8.0 + smoothstep(0.0, 0.10, h) * (1.0 - smoothstep(0.10, 0.3, h)) * gas.g * 1.1 * soft;
            sum += left * glow * metres;
            left *= exp(-dim * metres);
        }
    }
    o.fire = float4(sum, 0.0);
    o.rest.x = left;
    return o;
}

// The small picture at the twin's size: from the four small pixels around, those at the depth seen
// here, so that a fire behind or before an edge ends at it.
struct FireScaled { float4 fire [[color(0)]]; float2 rest [[color(1)]]; };
fragment FireScaled fragment_fire_upscale(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]], texture2d<float> fire [[texture(1)]],
                                          texture2d<float> rest [[texture(2)]], texture2d<float> depths [[texture(3)]],
                                          constant FireView &view [[buffer(0)]], constant float4 &from_small [[buffer(1)]]) {
    float per = from_small.x;                                           // y: how far down this fire's is; zw its size
    float seen = DEPTH_READ(uint2(in.position.xy + float2(view.right.w, view.up.w)), 0) / view.screen.z;
    float cell = 1.0 / length(view.ahead.xyz);                          // a cell's depth
    // All that lies behind the fire's box is behind the same flames: only depths in it are told apart
    // (the scenery's come in steps, and showed in the flames before them).
    float behind = dot(select(float3(0.0), float3(FIRE_LOW), view.ahead.xyz > 0.0) - view.from.xyz, view.ahead.xyz) * cell * cell;
    seen = min(seen, behind);
    float2 at = in.position.xy / per - 0.5, from = floor(at), w = at - from;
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

// The fire over the twin (its next draw where the game drew the flame): added in linear light, with
// a soft shoulder, so its heart goes to yellow-white and never to a flat colour.
fragment float4 fragment_fire_over(Plain in [[stage_in]], float4 behind [[color(0)]], texture2d<float> fire [[texture(0)]],
                                   texture2d<float> rest [[texture(1)]], constant float4 &first [[buffer(0)]]) {
    uint2 p = uint2(in.position.xy - first.xy);
    float3 glow = fire.read(p).rgb;
    float2 through = rest.read(p).rg;
    float3 base = pow(behind.rgb, 2.2), lit = through.y * float3(1.0, 0.40, 0.11);
    // What is dark takes a little of the light too: black cloth is not black in it.
    base = base + (base + 0.006) * lit;
    float3 out = 1.0 - (1.0 - saturate(base * through.x)) * exp(-glow);
    return float4(pow(out, 1.0 / 2.2), behind.a);
}
