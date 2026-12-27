
// --- Scorch marks (render/scorch.rs, renderer/scorch.rs) ---

// A mark on the scenery: the ground's numbers at the mark's own height (`location_place`), its middle on
// that ground and how far it reaches, how far over or under that ground it still lies (whole up to
// `near`, none from `far` on), how dark it is now and what makes it unlike the others.
struct Scorch {
    Plane plane; float2 middle; float kind; float z0; float height; float focal; float pitch_sin; float pitch_cos; float rise;
    float reach; float near; float far; float strength; float seed;
};

static float scorch_random(float2 cell) {
    float3 p = fract(cell.xyx * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}
static float scorch_noise(float2 p) {
    float2 cell = floor(p), t = fract(p);
    t = t * t * (3.0 - 2.0 * t);
    return mix(mix(scorch_random(cell), scorch_random(cell + float2(1, 0)), t.x),
               mix(scorch_random(cell + float2(0, 1)), scorch_random(cell + float2(1, 1)), t.x), t.y);
}
static float scorch_layers(float2 p) {
    return 0.55 * scorch_noise(p) + 0.3 * scorch_noise(p * 2.1 + 17.0) + 0.15 * scorch_noise(p * 4.3 + 41.0);
}

fragment float4 fragment_scorch(Plain in [[stage_in]], constant Scorch &s [[buffer(1)]], texture2d<float> depths [[texture(0)]]) {
    constant Plane &p = s.plane;
    float2 game = in.position.xy * float2(GAME_W, 480.0) / p.size - p.shift;
    float2 seen = map_point(p, game);
    if (any(game < p.clip_from) || any(game >= p.clip_to) || any(seen < 0.0) || any(seen >= p.map_size)) discard_fragment();
    // How high what is painted here lies over the mark's ground.
    float2 scale = float2(depths.get_width(), depths.get_height()) / p.map_size;
    float z = depths.read(min(uint2(seen * scale), uint2(depths.get_width() - 1, depths.get_height() - 1))).r;
    if (z >= 1.0) discard_fragment();
    float2 at, below, place; float up;
    location_place(game, z, p.camera, p.centre, p.map_size, p.pull, s.kind, s.z0, s.height, s.focal, s.pitch_sin, s.pitch_cos, s.rise, at, below, place, up);
    float lies = 1.0 - smoothstep(s.near, s.far, abs(up));
    if (lies <= 0.0) discard_fragment();
    // Its place by the even ground, not by its own depth: those come in steps, which would cut the mark in bands.
    float even = s.kind == 2.0 ? s.z0 : s.z0 + s.height / max(s.pitch_sin + (seen.y - 0.5 * p.map_size.y) / s.focal * s.pitch_cos, 1e-3);
    location_place(game, even, p.camera, p.centre, p.map_size, p.pull, s.kind, s.z0, s.height, s.focal, s.pitch_sin, s.pitch_cos, s.rise, at, below, place, up);
    float2 off = (place - s.middle) / s.reach;
    float far = length(off);
    if (far >= 1.0) discard_fragment();
    // Soot flung outward: it reaches further some ways than others, in streaks that fray at their ends.
    float2 way = off / max(far, 1e-4);
    float2 seed = float2(s.seed * 7.13, s.seed * 3.71);
    float streaks = scorch_noise(way * 4.0 + seed) * 0.35 + scorch_noise(way * 8.0 + seed) * 0.65;
    float patches = scorch_layers(off * 6.0 + seed) - 0.5, grain = scorch_layers(off * 30.0 + seed) - 0.5;
    // The burned middle, nearly black with a ragged side; the thinner soot around it; the streaks beyond.
    float burned = 1.0 - smoothstep(0.32, 0.46, far + 0.45 * patches + 0.3 * grain);
    float soot = 1.0 - smoothstep(0.40, 0.80, far + 0.5 * patches + 0.5 * grain);
    // (Their sides are blurred, the more the further out: sharp ones look drawn with a pen.)
    float blur = mix(0.14, 0.26, smoothstep(0.3, 0.8, far));
    float flung = smoothstep(0.6 - blur, 0.6 + blur, streaks + 0.08 * grain) * (1.0 - smoothstep(0.5, 1.0, far));
    float dark = 1.0 - (1.0 - 0.82 * burned) * (1.0 - 0.6 * soot) * (1.0 - 0.8 * flung);
    dark *= 1.0 - smoothstep(0.85, 1.0, far);
    float a = clamp(dark, 0.0, 0.95) * lies * s.strength;
    return float4(float3(0.030, 0.025, 0.021) * a, a);
}
