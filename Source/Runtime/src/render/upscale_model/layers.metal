// The networks' layers on the GPU (gpu.rs), in half or full precision: `real` and its vectors, which gpu.rs names before this
// text. Pictures are buffers of pixels in rows, a pixel's channels together, four to a real4. The 3x3 convolutions are Winograd's, the 17x17 ones
// multiplications of Fourier transforms, as on the CPU (cpu.rs, weights.rs).
constant uint POINTS = 6;
constant uint STEP = 4;

// The picture's side; a layer's input and output channels in fours; the squares of 4x4 pixels in a row, and the
// first row of squares this pass makes and how many: a pass's points stay small enough for the GPU's cache.
struct Layer { uint side; uint from; uint to; uint across; uint first; uint rows; };

// Squares go in fours, a channel's four values together.
uint place(uint point, uint square, uint channel, uint channels, constant Layer &l) {
    return ((point * (l.across * l.rows / 4) + square / 4) * channels + channel) * 4 + square % 4;
}

void into_points(thread real4 *t, uint at, uint apart) {
    real4 a = t[at], b = t[at + apart], c = t[at + 2 * apart], d = t[at + 3 * apart], e = t[at + 4 * apart], f = t[at + 5 * apart];
    real4 ec = e - c, db = d - b, even = e - real(4.0) * c, odd = d - real(4.0) * b;
    t[at] = real(4.0) * (a - c) + ec;
    t[at + apart] = even + odd;
    t[at + 2 * apart] = even - odd;
    t[at + 3 * apart] = ec + real(2.0) * db;
    t[at + 4 * apart] = ec - real(2.0) * db;
    t[at + 5 * apart] = f - d - real(4.0) * db;
}

void from_points(thread real4 *t, uint at, uint apart) {
    real4 a = t[at], b = t[at + apart], c = t[at + 2 * apart], d = t[at + 3 * apart], e = t[at + 4 * apart], f = t[at + 5 * apart];
    real4 even = b + c, odd = b - c, even2 = d + e, odd2 = d - e;
    t[at] = a + even + even2;
    t[at + apart] = odd + real(2.0) * odd2;
    t[at + 2 * apart] = even + real(4.0) * even2;
    t[at + 3 * apart] = odd + real(8.0) * odd2 + f;
}

// The transforms' grid: neighbouring threads work on what lies together in the points, four squares of a
// channel, then the next channel; then the next four squares.
struct Square { uint2 at; uint number; uint channel; };
Square square_of(uint2 at, constant Layer &l) {
    uint number = at.y * 4 + at.x % 4;
    return { uint2(number % l.across, number / l.across), number, at.x / 4 };
}

kernel void squares_in(device const real4 *picture [[buffer(0)]], device real4 *points [[buffer(1)]],
                       constant Layer &l [[buffer(2)]], uint2 at [[thread_position_in_grid]]) {
    real4 t[POINTS * POINTS];
    Square s = square_of(at, l);
    int2 corner = int2(s.at.x, s.at.y + l.first) * int(STEP) - 1;
    for (uint p = 0; p < POINTS * POINTS; p++) {
        int2 q = corner + int2(p % POINTS, p / POINTS);
        bool inside = all(q >= 0) && all(q < int(l.side));
        t[p] = inside ? picture[(uint(q.y) * l.side + uint(q.x)) * l.from + s.channel] : real4(real(0.0));
    }
    for (uint x = 0; x < POINTS; x++) into_points(t, x, POINTS);
    for (uint y = 0; y < POINTS; y++) into_points(t, y * POINTS, 1);
    for (uint p = 0; p < POINTS * POINTS; p++) points[place(p, s.number, s.channel, l.from, l)] = t[p];
}

// at: eight output channels, four squares, a point.
kernel void multiply(device const real4 *points [[buffer(0)]], device real4 *products [[buffer(1)]],
                     constant Layer &l [[buffer(2)]], device const real4x4 *weights [[buffer(3)]],
                     uint3 at [[thread_position_in_grid]]) {
    uint o = at.x * 2;
    device const real4 *v = points + place(at.z, at.y * 4, 0, l.from, l);
    device const real4x4 *a = weights + (at.z * l.to + o) * l.from, *b = a + l.from;
    real4 s0 = 0, s1 = 0, s2 = 0, s3 = 0, t0 = 0, t1 = 0, t2 = 0, t3 = 0;
    for (uint i = 0; i < l.from; i++) {
        real4x4 m = a[i], n = b[i];
        real4 v0 = v[i * 4], v1 = v[i * 4 + 1], v2 = v[i * 4 + 2], v3 = v[i * 4 + 3];
        s0 += m * v0; s1 += m * v1; s2 += m * v2; s3 += m * v3;
        t0 += n * v0; t1 += n * v1; t2 += n * v2; t3 += n * v3;
    }
    device real4 *out = products + place(at.z, at.y * 4, o, l.to, l);
    out[0] = s0; out[1] = s1; out[2] = s2; out[3] = s3;
    out[4] = t0; out[5] = t1; out[6] = t2; out[7] = t3;
}

// What a convolution's result becomes at once, some with what another picture holds there: network.rs, `Finish`.
constant uint FINISH [[function_constant(0)]];
constant uint MISH = 1, RELU = 2, SILU = 3, ATTENTION = 4, ADD = 5, GATE = 6;

real4 sigmoid(real4 v) { return real4(1.0 / (1.0 + exp(-float4(v)))); }

real4 finished(real4 v, real4 other) {
    if (FINISH == MISH) {
        float4 e = exp(min(float4(v), 20.0));
        e = e * (e + 2.0);
        return v * real4(e / (e + 2.0));
    }
    if (FINISH == RELU) return max(v, real(0.0));
    if (FINISH == SILU) return v * sigmoid(v);
    if (FINISH == ATTENTION) return other * sigmoid(v);
    if (FINISH == ADD) return v + other;
    if (FINISH == GATE) return (other + v) * (sigmoid(v) - real(0.5));
    return v;
}

kernel void squares_out(device const real4 *products [[buffer(0)]], device real4 *picture [[buffer(1)]],
                        constant Layer &l [[buffer(2)]], device const real4 *bias [[buffer(3)]],
                        device const real4 *other [[buffer(4)]], uint2 at [[thread_position_in_grid]]) {
    real4 t[POINTS * POINTS];
    Square s = square_of(at, l);
    for (uint p = 0; p < POINTS * POINTS; p++) t[p] = products[place(p, s.number, s.channel, l.to, l)];
    for (uint x = 0; x < POINTS; x++) from_points(t, x, POINTS);
    for (uint y = 0; y < STEP; y++) {
        from_points(t, y * POINTS, 1);
        for (uint x = 0; x < STEP; x++) {
            uint o = (((s.at.y + l.first) * STEP + y) * l.side + s.at.x * STEP + x) * l.to + s.channel;
            picture[o] = finished(t[y * POINTS + x] + bias[s.channel], FINISH >= ATTENTION ? other[o] : real4(real(0.0)));
        }
    }
}

// The Fourier transform of 64x64 pixels.
constant uint SIDE = 64;
constant uint MARGIN = 8;
constant uint PART = SIDE - 2 * MARGIN;

float2 times(float2 a, float2 b) { return float2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x); }

// Four values transformed, in their place; way: -1 there, 1 back.
void four(thread float2 &a, thread float2 &b, thread float2 &c, thread float2 &d, float way) {
    float2 ac = a + c, a_c = a - c, bd = b + d, b_d = (b - d).yx * float2(-way, way);
    a = ac + bd; b = a_c + b_d; c = ac - bd; d = a_c - b_d;
}

// Eight values transformed, in their place.
void eight(thread float2 *v, float way) {
    const float r = M_SQRT1_2_F;
    four(v[0], v[2], v[4], v[6], way);
    four(v[1], v[3], v[5], v[7], way);
    float2 o1 = times(v[3], float2(r, way * r)), o2 = v[5].yx * float2(-way, way), o3 = times(v[7], float2(-r, way * r));
    float2 e0 = v[0], e1 = v[2], e2 = v[4], e3 = v[6], o0 = v[1];
    v[0] = e0 + o0; v[1] = e1 + o1; v[2] = e2 + o2; v[3] = e3 + o3;
    v[4] = e0 - o0; v[5] = e1 - o1; v[6] = e2 - o2; v[7] = e3 - o3;
}

// A transform of 64 is two steps of eight: a thread takes every eighth value from `i`, and leaves its
// results as many apart (`half_way`); then eight neighbours, whose results belong every eighth from `i`.
void half_way(thread float2 *v, uint i, constant float2 *roots, float way) {
    eight(v, way);
    for (uint k = 1; k < 8; k++) v[k] = times(v[k], roots[i * k] * float2(1.0, -way));
}

// The square's transform across, after its first step: 512 threads, each eight values.
void rest_across(threadgroup float2 *square, thread float2 *v, uint line, uint i, float way) {
    for (uint k = 0; k < 8; k++) square[line * SIDE + k * 8 + i] = v[k];
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint k = 0; k < 8; k++) v[k] = square[line * SIDE + i * 8 + k];
    eight(v, way);
    threadgroup_barrier(mem_flags::mem_threadgroup);
}

// And down, from the finished rows to the values a thread ends with: row k * 8 + i of column `line`.
void down(threadgroup float2 *square, thread float2 *v, uint line, uint i, constant float2 *roots, float way) {
    for (uint k = 0; k < 8; k++) v[k] = square[(k * 8 + i) * SIDE + line];
    half_way(v, i, roots, way);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint k = 0; k < 8; k++) square[(k * 8 + i) * SIDE + line] = v[k];
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint k = 0; k < 8; k++) v[k] = square[(i * 8 + k) * SIDE + line];
    eight(v, way);
}

// `first`: the row of squares this pass starts at.
struct Large { uint side; uint across; uint first; };

// group: a square's column and row, two channels.
kernel void large_in(device const real2 *picture [[buffer(0)]], device float2 *spectrum [[buffer(1)]],
                     constant Large &l [[buffer(2)]], constant float2 *roots [[buffer(3)]],
                     threadgroup float2 *square [[threadgroup(0)]],
                     uint3 group [[threadgroup_position_in_grid]], uint thread_index [[thread_index_in_threadgroup]]) {
    group.y += l.first;
    float2 v[8];
    uint line = thread_index / 8, i = thread_index % 8;
    int2 corner = int2(group.xy * PART) - int(MARGIN);
    for (uint k = 0; k < 8; k++) {
        int2 q = corner + int2(k * 8 + i, line);
        bool inside = all(q >= 0) && all(q < int(l.side));
        v[k] = inside ? float2(picture[(uint(q.y) * l.side + uint(q.x)) * 32 + group.z]) : float2(0.0);
    }
    half_way(v, i, roots, -1.0);
    rest_across(square, v, line, i, -1.0);
    for (uint k = 0; k < 8; k++) square[line * SIDE + k * 8 + i] = v[k];
    threadgroup_barrier(mem_flags::mem_threadgroup);
    down(square, v, line, i, roots, -1.0);
    uint base = ((group.y * l.across + group.x) * 8 + group.z) * SIDE * SIDE;
    for (uint k = 0; k < 8; k++) spectrum[base + (k * 8 + i) * SIDE + line] = v[k];
}

// at: a frequency, a square.
kernel void large_multiply(device const float2 *spectrum [[buffer(0)]], device float2 *products [[buffer(1)]],
                           device const real4 *weights [[buffer(2)]], constant uint &first [[buffer(3)]], uint2 at [[thread_position_in_grid]]) {
    uint f = at.x, base = (first + at.y) * 8 * SIDE * SIDE;
    uint opposite = (SIDE - f / SIDE) % SIDE * SIDE + (SIDE - f % SIDE) % SIDE;
    float2 sums[8] = {};
    for (uint p = 0; p < 8; p++) {
        float2 z = spectrum[base + p * SIDE * SIDE + f], m = spectrum[base + p * SIDE * SIDE + opposite] * float2(1.0, -1.0);
        // Per output pair: the straight weight, then the mirrored one.
        device const real4 *w = weights + (f * 8 + p) * 8;
        for (uint q = 0; q < 8; q++) {
            float4 v = float4(w[q]);
            sums[q] += times(z, v.xy) + times(m, v.zw);
        }
    }
    for (uint q = 0; q < 8; q++) products[base + q * SIDE * SIDE + f] = sums[q];
}

// Back, into the picture's first 16 channels.
kernel void large_out(device const float2 *products [[buffer(0)]], device real2 *picture [[buffer(1)]],
                      constant Large &l [[buffer(2)]], constant float2 *roots [[buffer(3)]],
                      device const real2 *bias [[buffer(4)]], threadgroup float2 *square [[threadgroup(0)]],
                      uint3 group [[threadgroup_position_in_grid]], uint thread_index [[thread_index_in_threadgroup]]) {
    group.y += l.first;
    float2 v[8];
    uint line = thread_index / 8, i = thread_index % 8;
    uint base = (((group.y * l.across + group.x) * 8 + group.z) * SIDE + line) * SIDE;
    for (uint k = 0; k < 8; k++) v[k] = products[base + k * 8 + i];
    half_way(v, i, roots, 1.0);
    rest_across(square, v, line, i, 1.0);
    for (uint k = 0; k < 8; k++) square[line * SIDE + k * 8 + i] = v[k];
    threadgroup_barrier(mem_flags::mem_threadgroup);
    down(square, v, line, i, roots, 1.0);
    uint column = group.x * PART + line;
    if (line >= PART || column >= l.side) return;
    for (uint k = 0; k < 8; k++) {
        uint y = k * 8 + i, row = group.y * PART + y;
        if (y < PART && row < l.side) picture[(row * l.side + column) * 32 + group.z] = real2(v[k] / float(SIDE * SIDE)) + bias[group.z];
    }
}

// The 1x1 convolution. FOURS: the input's channels in fours; ONTO: added to what is there. at: eight output channels, four pixels.
constant uint FOURS [[function_constant(1)]];
constant bool ONTO [[function_constant(2)]];

kernel void mix_channels(device const real4 *input [[buffer(0)]], device real4 *output [[buffer(1)]],
                         device const real4x4 *weights [[buffer(2)]], device const real4 *bias [[buffer(3)]],
                         uint2 at [[thread_position_in_grid]]) {
    uint o = at.x * 2;
    device const real4 *v = input + at.y * 4 * FOURS;
    device const real4x4 *a = weights + o * FOURS, *b = a + FOURS;
    real4 s[4] = {}, t[4] = {};
    for (uint i = 0; i < FOURS; i++) {
        real4x4 m = a[i], n = b[i];
        for (uint p = 0; p < 4; p++) {
            real4 w = v[p * FOURS + i];
            s[p] += m * w;
            t[p] += n * w;
        }
    }
    for (uint p = 0; p < 4; p++) {
        device real4 *out = output + (at.y * 4 + p) * FOURS + o;
        out[0] = s[p] + bias[o] + (ONTO ? out[0] : real(0.0));
        out[1] = t[p] + bias[o + 1] + (ONTO ? out[1] : real(0.0));
    }
}

// The group normalization's sums, of the values and of their squares, per group of 16 channels: of 64 pixels...
kernel void sum_pixels(device const real4 *input [[buffer(0)]], device float4x2 *sums [[buffer(1)]], uint at [[thread_position_in_grid]]) {
    float4x2 s = float4x2(0.0);
    for (uint p = 0; p < 64; p++) {
        for (uint i = 0; i < 16; i++) {
            float4 v = float4(input[(at * 64 + p) * 16 + i]);
            s[i / 4] += float2(dot(v, 1.0), dot(v, v));
        }
    }
    sums[at] = s;
}

// ...and of 64 sums.
kernel void sum_sums(device const float4x2 *from [[buffer(0)]], device float4x2 *to [[buffer(1)]], uint at [[thread_position_in_grid]]) {
    float4x2 s = float4x2(0.0);
    for (uint i = 0; i < 64; i++) s += from[at * 64 + i];
    to[at] = s;
}

// Each group brought to mean 0 and variance 1, scaled and moved per channel: the factor, then what is
// added, of four channels.
kernel void norm_values(device const float4x2 *sums [[buffer(0)]], device float4 *values [[buffer(1)]],
                        constant uint &side [[buffer(3)]], constant float4 *weight [[buffer(4)]], constant float4 *bias [[buffer(5)]],
                        uint at [[thread_position_in_grid]]) {
    // The last 64 sums, or fewer.
    float2 s = 0.0;
    for (uint i = 0; i < side * side / 4096; i++) s += sums[i][at / 4];
    s /= float(side * side * 16);
    float4 factor = weight[at] * rsqrt(s.y - s.x * s.x + 1e-5);
    values[at * 2] = factor;
    values[at * 2 + 1] = bias[at] - s.x * factor;
}

// Added to the block's input. at: four channels, a pixel.
kernel void normalize_onto(device const real4 *input [[buffer(0)]], device real4 *output [[buffer(1)]],
                           device const float4 *values [[buffer(2)]], uint2 at [[thread_position_in_grid]]) {
    uint i = at.y * 16 + at.x;
    output[i] += real4(float4(input[i]) * values[at.x * 2] + values[at.x * 2 + 1]);
}

float3 colour(uint v) { return float3(v >> 16 & 255, v >> 8 & 255, v & 255) / 255.0; }

// `shifts`: how many times the source is there, moved (network.rs, `SHIFTS`), its channels one after the other; none: once, unmoved,
// with a fourth channel of nothing. `base`: network.rs, `Base`.
struct Ends { float3 mean; uint side; uint shifts; uint base; };

kernel void picture_in(device const uint *picture [[buffer(0)]], device real *output [[buffer(1)]],
                       constant Ends &e [[buffer(3)]], constant int2 *shifts [[buffer(4)]], uint2 at [[thread_position_in_grid]]) {
    uint pixel = at.y * e.side + at.x;
    if (e.shifts == 0) {
        real3 c = real3(colour(picture[pixel]) - e.mean);
        for (uint i = 0; i < 4; i++) output[pixel * 4 + i] = i < 3 ? c[i] : real(0.0);
    }
    for (uint s = 0; s < e.shifts; s++) {
        int2 q = int2(at) + shifts[s];
        bool inside = all(q >= 0) && all(q < int(e.side));
        real3 c = inside ? real3(colour(picture[uint(q.y) * e.side + uint(q.x)]) - e.mean) : real3(real(0.0));
        for (uint i = 0; i < 3; i++) output[(pixel * e.shifts + s) * 3 + i] = c[i];
    }
}

// The fine pixels, four each way for a pixel: the network's 48 outputs added to its base.
kernel void picture_out(device const uint *picture [[buffer(0)]], device const real *last [[buffer(1)]],
                        device uint *fine [[buffer(2)]], constant Ends &e [[buffer(3)]], constant float4 *cubic [[buffer(4)]],
                        uint2 at [[thread_position_in_grid]]) {
    uint2 pixel = at / 4, within = at % 4;
    float3 base = 0.0;
    if (e.base == 1) {
        base = colour(picture[pixel.y * e.side + pixel.x]);
    } else if (e.base == 2) {
        int2 first = int2(pixel) - select(int2(1), int2(2), within < 2);
        for (int y = 0; y < 4; y++) {
            for (int x = 0; x < 4; x++) {
                int2 q = clamp(first + int2(x, y), 0, int(e.side) - 1);
                base += cubic[within.x][x] * cubic[within.y][y] * colour(picture[uint(q.y) * e.side + uint(q.x)]);
            }
        }
    }
    device const real *v = last + (pixel.y * e.side + pixel.x) * 48 + within.y * 4 + within.x;
    uint3 c = uint3(round(saturate(float3(v[0], v[16], v[32]) + base) * 255.0));
    fine[at.y * e.side * 4 + at.x] = c.x << 16 | c.y << 8 | c.z;
}
