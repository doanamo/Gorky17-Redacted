// --- The light on the models at each pixel (render/model_light.rs; Runtime/Light.md, "Light at each pixel") ---

// How bright the sky's and the light's part are, and the most both give a round body on the whole: about what the game's
// own light and the shadows' shading of it (`shadow_light`) gave.
constant float SKY_LEAST = 0.36, SKY = 0.42, SUN = 0.86, WHOLE = 1.05;
// The same for wet flesh, which shines besides, and for a crate's or a gun's flat faces, each all lit or all dark.
constant float WHOLE_WET = 0.76, WHOLE_FLAT = 0.72;
// How far light and relief may go, as logarithms, on the darkest and on the brightest paint: at most to 0.66 and 0.52
// of the colour, and to 1.3 and 1.27 times it. Unlike by more, dark skins got brighter and pale ones darker on the whole.
constant float SHINE_MOST = 0.7;
constant float2 DARKER = float2(0.42, 0.65), BRIGHTER = float2(0.26, 0.24);
// How far the light goes around a body, on cloth and more on skin and flesh; there the red goes furthest.
constant float AROUND = 0.30;
constant float3 AROUND_SOFT = float3(0.45, 0.16, 0.10);

// How bright a body's rim light is on the side it is lit from and on the other, and the colour that one leans to.
constant float RIM_TOWARD = 2.9, RIM_AWAY = 0.8;
// How far it reaches into the body, as a share of a person's height.
constant float RIM_REACH = 0.034;
// The least of each colour in it, against its brightness.
constant float RIM_PUREST = 0.16;
// Between which heights it grows, against the middle of the body, and the least that middle counts as (of a person's height), so one lying on
// the ground has none.
constant float RIM_KNEES = 0.5, RIM_WAIST = 0.85, RIM_LOW = 0.2;
constant float3 RIM_COOL = float3(0.25, 0.85, 1.75);

// The lights of attacks and fire on a body (`shone_on`): how strong they are where they are half of its light in a place as bright as
// the picture's mean, how much of the rest they then take from the side turned away, their rim, and how strong they are before they count in full.
constant float SHONE_HALF = 0.3, SHONE_DARK = 0.72, SHONE_RIM = 4.8, SHONE_NEAR = 0.7;

// Where `shadowing` looks around a point: a spiral over a disc.
constant int NEAR_TAPS = 28;

struct Material { float2 slope; float shine; float soft; float painted; float grain; };

// A pixel's step on the screen (game pixels right and down, depth) in the viewer's axes, at depth `d`.
static float3 step_seen(constant Look &l, float3 way, float d) {
    float far = l.steps[0].w != 0.0 ? d : 1.0;
    return l.steps[0].xyz * (way.x * far) + l.steps[1].xyz * (way.y * far) + l.steps[2].xyz * way.z;
}

// How much of the sky reaches a point past the limbs and gear close by: from the outlines' depths, as
// ambient occlusion (Jimenez et al. 2016 name the terms). Only bodies are in them, so the scenery darkens none.
static float shadowing(constant Shading &s, texture2d<uint> outlines, float3 at, float3 n) {
    constant Look &l = s.look;
    float2 size = float2(outlines.get_width(), outlines.get_height());
    float2 per_game = size / float2(GAME_W, 480.0);
    float2 here = at.xy * s.scale.xy * per_game;
    float reach = l.light.w / max(length(step_seen(l, float3(1.0, 0.0, 0.0), at.z)), 1e-6);    // game pixels
    // The same spiral for every pixel: turned from one to the next it is grain or a pattern on the cloth.
    float shut = 0.0;
    for (int i = 0; i < NEAR_TAPS; i++) {
        float r = sqrt((float(i) + 0.5) / float(NEAR_TAPS)), a = 2.39996 * float(i);
        float2 o = float2(cos(a), sin(a)) * r * reach;
        uint there = outlines.read(uint2(clamp(here + o * per_game, float2(0.0), size - 1.0))).r;
        if (there >> 24 == 0) continue;
        float3 to = step_seen(l, float3(o, float(there & 0xffffff) / 16777215.0 - at.z), at.z);
        float far = length(to);
        shut += max(dot(n, to) / max(far, 1e-6) - 0.15, 0.0) * saturate(1.0 - far / (2.0 * l.light.w));
    }
    return pow(saturate(1.0 - 3.0 * shut / float(NEAR_TAPS)), 1.2);
}

// A smooth grain (0 mean, about -0.5 to 0.5) at `p`, one hill a unit.
static float cloth_grain(float2 p) {
    float2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float4 h = fract(sin(float4(dot(i, float2(127.1, 311.7)), dot(i + float2(1.0, 0.0), float2(127.1, 311.7)),
                                dot(i + float2(0.0, 1.0), float2(127.1, 311.7)), dot(i + 1.0, float2(127.1, 311.7)))) * 43758.5453);
    return mix(mix(h.x, h.y, f.x), mix(h.z, h.w, f.x), f.y) - 0.5;
}

// The light `t` on a colour as bright as `bright`, held between an ambient light and a limit: alone, light, limbs' shade, relief
// and toned-down paint multiply to black in the folds and to a glare on the ridges. Dark paint is a fold's shadow
// already, bright paint a highlight, so each can go less far that way. The hue of `t` stays, or the red goes last.
static float3 held(float3 t, float bright, float strength) {
    float whole = max(luminance(t), 1e-4), x = log(whole);
    float low = strength * mix(DARKER.x, DARKER.y, smoothstep(0.04, 0.35, bright)), high = strength * mix(BRIGHTER.x, BRIGHTER.y, smoothstep(0.3, 0.75, bright));
    x = x < 0.0 ? -low * (1.0 - exp(x / low)) : high * (1.0 - exp(-x / high));
    return t / whole * exp(x);
}

// How much of the rim light a surface turned to `n` gets: a light beside and a little behind the body, that grows around it
// toward its edge. So a crate's flat side has one light all over, and a body no line along its outline.
static float back_light(constant Shading &s, float3 n) {
    float3 from = normalize(float3(s.rim_from.x, -s.rim_from.y, -0.15));
    float toward = saturate((dot(n, from) + 0.1) / 1.1);
    return toward * toward * (1.0 - saturate(n.z));
}

// A person's height in game pixels at depth `d`. (`light.w` is what 3.2 of the models' lengths are, a person 27: model_light.rs.)
static float person_seen(constant Look &l, float d) {
    return 8.4 * l.light.w / max(length(step_seen(l, float3(1.0, 0.0, 0.0), d)), 1e-6);
}

// How far a body's rim light reaches into it, in game pixels at `at`: a share of a person's height there, so it is as wide on
// everyone in a battle however near the camera is, wider on a larger monster and narrower on a small one,
// whose thin limbs it would cover.
static float body_rim_width(constant Shading &s, float3 at) {
    float tall = s.look.steps[2].w / 0.6;
    return RIM_REACH * person_seen(s.look, at.z) * (tall > 1.0 ? sqrt(tall) : clamp(tall / 0.8, 0.4, 1.0));
}

// How much of its rim light a body has at `at`: an accent on the upper body, none on the legs, where bodies glowed and hovered over the ground. By the
// true height above the feet, as from above much of a crawling body is drawn below them, against the middle of the body.
static float body_rim_high(constant Shading &s, float3 at) {
    constant Look &l = s.look;
    float2 off = at.xy * s.scale.xy - 0.5 - s.feet.xy;
    float high = dot(step_seen(l, float3(off, at.z - l.steps[1].w), at.z), l.up.xyz) / (8.4 * l.light.w);
    return smoothstep(RIM_KNEES, RIM_WAIST, high / max(l.steps[2].w, RIM_LOW));
}

// The colour `c`, as bright, with at least a share of each of the three in it: a yellow light on yellow skin is neon.
static float3 body_rim_colour(float3 c) {
    float l = max(luminance(c), 1e-5);
    c /= l;
    return l * mix(float3(1.0), c, min(1.0, (1.0 - RIM_PUREST) / max(1.0 - min3(c.r, c.g, c.b), 1e-3)));
}

// The scenery's light for it: hardly less by a weak light than by a strong one, as characters side by side had edges of
// different styles, but none in the dark.
static float3 body_rim_light(float3 rim) {
    float l = luminance(rim);
    return l > 0.0 ? rim / l * pow(l, 0.3) * smoothstep(0.0, 0.3, l) : 0.0;
}

// The rim light on a body, on the colour `c` as lit, `own` as painted, its surface facing `n`; `rim`: the scenery's light for it, `high`: how
// much of it is left at this height. The first is on the side the body is lit from, nearly alike on everyone, as characters
// side by side had edges of different styles, and gone only in the dark. The second, a softer cool one on the other side, comes
// with a strong light alone. Where they lie goes by the figure's outline, so they are as wide on an arm as on a back and folds inside have
// none; how strong they are there by how the surface turns, so they are no drawn line. `near`: how near the outline is toward the light, `far`
// away from it (0 to 1).
static float3 body_rim(constant Shading &s, float3 c, float3 own, float3 rim, float high, float3 n, float near, float far) {
    float side = dot(n.xy, normalize(float2(s.rim_from.x, -s.rim_from.y) + 1e-5)), l = luminance(rim) / max(s.rim.w, 0.01);
    // An outline aslant to the light is as near as one across it, and a flat wing seen from the front has its edge too.
    near = saturate(1.55 * near);
    float first = RIM_TOWARD * smoothstep(0.0, 0.12, l) * pow(max(l, 1e-4), 0.15) * pow(near, 2.6) * mix(0.7, 1.0, smoothstep(0.0, 0.7, side));
    float second = RIM_AWAY * smoothstep(0.35, 1.5, l) * pow(far, 1.6) * mix(0.35, 1.0, smoothstep(0.0, 0.7, -side));
    // A purer light than the scenery's: grey on black cloth is a veil.
    float3 light = max(mix(float3(1.0), rim / max(luminance(rim), 1e-4), 1.9), 0.0), cool = mix(s.look.place.rgb, RIM_COOL, 0.6);
    // In the cloth's own colour, or it is a grey veil, but not much less on black cloth than on skin; the first paler and stronger over
    // bright paint, where it hardly showed, but at its very edge alone, or it floods the body.
    float3 under = pow(saturate(c), 2.2), paint = pow(saturate(own), 2.2) + 0.01;
    float shade = luminance(paint);
    float3 on = mix(float3(1.0), paint / shade, mix(0.65, 0.15, smoothstep(0.04, 0.2, shade))) * (0.12 + 1.0 * sqrt(shade));
    float3 add = s.rim.w * high * (body_rim_colour(on * light) * first * (1.0 + min(12.0 * luminance(under), 4.5) * near * near) + body_rim_colour(on * cool) * second);
    // Added so that it nears white softly.
    return s.light.w == 2.0 ? pow(add, 1.0 / 2.2) : pow(1.0 - (1.0 - under) * exp(-add), 1.0 / 2.2);
}

// The lights of attacks and fire on a body at `at`, as one: the way to them, their colour, how strong they are there, and their
// share of all its light, by how bright it is otherwise (`around`), as eyes adapt to the brightest: a flame counts for more in the dark.
static Shone shone_on(constant Shading &s, float3 at, float around) {
    constant Look &l = s.look;
    float2 off = at.xy * s.scale.xy - 0.5 - s.feet.xy;
    float3 here = step_seen(l, float3(off, at.z - l.steps[1].w), at.z);
    Shone o = { float3(0.0), float3(0.0), 0.0, 0.0 };
    for (int i = 0; i < SHINES; i++) {
        float4 colour = l.shine_colours[i];
        if (colour.w <= 0.0) break;
        float3 way = l.shines[i].xyz - here;
        float away = length(way), metres = away / colour.w, share = away * l.shines[i].w;
        if (share >= 1.0) continue;
        // As it falls off in effect_lights.metal.
        float ends = 1.0 - share * share, strong = max3(colour.r, colour.g, colour.b) * ends * ends / (0.6 + 0.4 * metres * metres);
        o.to += way / max(away, 1e-6) * strong;
        o.colour += colour.rgb * strong;
        o.strong += strong;
    }
    // Lights on two sides leave none dark.
    float one = length(o.to) / max(o.strong, 1e-6);
    o.to = o.to / max(length(o.to), 1e-6);
    o.colour /= max(luminance(o.colour), 1e-4);
    // (A far flash is weak however dark it is: who stands by has no part in it.)
    o.share = one * smoothstep(0.0, SHONE_NEAR, o.strong) * o.strong / (o.strong + SHONE_HALF * clamp(around, 0.35, 1.5));
    return o;
}

// What is left of the body's other light where its surface faces `n`.
static float shone_dark(Shone o, float3 n) {
    return 1.0 - SHONE_DARK * o.share * (1.0 - smoothstep(-0.4, 0.5, dot(n, o.to)));
}

// Their rim, as `body_rim`'s first, but by a stronger light stronger; hardly any of one straight before the body, which lights it whole.
static float3 shone_rim(Shone o, float3 c, float3 own, float3 n, float near) {
    near = saturate(1.55 * near);
    float side = dot(n.xy, normalize(o.to.xy + 1e-5));
    float rim = SHONE_RIM * o.share * (1.0 + 0.4 * min(o.strong, 3.0)) * pow(near, 2.2) * smoothstep(-0.1, 0.6, side) * smoothstep(0.2, 0.7, length(o.to.xy));
    float3 under = pow(saturate(c), 2.2), paint = pow(saturate(own), 2.2) + 0.01;
    float shade = luminance(paint);
    float3 on = mix(float3(1.0), paint / shade, 0.3) * (0.2 + sqrt(shade));
    return pow(1.0 - (1.0 - under) * exp(-body_rim_colour(on * o.colour) * rim), 1.0 / 2.2);
}

// How much light a surface as rough as `rough` throws back from `to_light` toward the viewer (GGX, its
// height-correlated shadowing joined with the division).
static float glint(float3 n, float3 to_light, float rough) {
    float3 v = float3(0.0, 0.0, 1.0), h = normalize(to_light + v);
    float a = rough * rough, a2 = a * a;
    float nh = saturate(dot(n, h)), nl = saturate(dot(n, to_light)), nv = max(saturate(n.z), 0.05), vh = saturate(h.z);
    float d = a2 / max(M_PI_F * pow(nh * nh * (a2 - 1.0) + 1.0, 2.0), 1e-5);
    float shadow = 0.5 / max(mix(2.0 * nl * nv, nl + nv, a), 1e-4);
    return d * shadow * nl * (0.045 + 0.955 * pow(1.0 - vh, 5.0));
}

// The model's colour `c` (the game's light on its skin) with the light, the materials and the place's colour.
static float3 model_light(float3 c, Out in, constant Shading &s, texture2d<uint> outlines, texture2d<float> slopes, texture2d<float> surfaces, thread float4 &edge) {
    constexpr sampler smooth(coord::normalized, address::repeat, filter::linear, mip_filter::linear);
    constant Look &l = s.look;
    float materials = l.on.y;
    uint debug = uint(l.up.w) >> 1;                        // --model-light-debug
    float3 across = step_seen(l, float3(s.scale.x, 0.0, dfdx(in.position.z)), in.position.z);
    float3 down = step_seen(l, float3(0.0, s.scale.y, dfdy(in.position.z)), in.position.z);
    // A smoothed model's normals come with its points; a gun's or a crate's are its flat faces'.
    float3 n;
    if ((uint(l.up.w) & 1) != 0) n = normalize(in.normal);
    else { n = normalize(cross(across, down)); if (n.z < 0.0) n = -n; }
    float3 plain = n;
    edge = float4(plain, 1.0);

    Material m = { float2(0.0), 0.0, 0.0, 0.0, 0.0 };
    if (materials > 0.0) {
        float4 surface = surfaces.sample(smooth, in.uv);
        m = { slopes.sample(smooth, in.uv).xy * 2.5 * materials, surface.x, surface.y, surface.z * materials, surface.w * materials };
        // The texture's sides on the surface (Mikkelsen 2010: from the pixels beside, without tangents).
        float2 u = float2(dfdx(in.uv.x), dfdy(in.uv.x)), v = float2(dfdx(in.uv.y), dfdy(in.uv.y));
        float3 r1 = cross(down, plain), r2 = cross(plain, across);
        float turned = dot(across, r1) < 0.0 ? -1.0 : 1.0;
        float3 to_u = turned * (u.x * r1 + u.y * r2), to_v = turned * (v.x * r1 + v.y * r2);
        // Seen from the side, relief would turn the surface away from the viewer: dark and pale specks along the outline.
        m.slope *= smoothstep(0.05, 0.55, plain.z);
        n = normalize(plain - m.slope.x * to_u / max(length(to_u), 1e-9) - m.slope.y * to_v / max(length(to_v), 1e-9));
        // The cloth's grain, gone before it is finer than a pixel.
        float fine = 1.0 - smoothstep(0.35, 0.8, max(length(u), length(v)) * 640.0);
        if (m.grain * fine > 0.0) c *= 1.0 + 0.16 * m.grain * fine * (cloth_grain(in.uv * 640.0) + 0.6 * cloth_grain(in.uv * 290.0 + 7.3));
    }

    if (debug == 1) return n * 0.5 + 0.5;
    if (debug == 4) return float3(m.shine, m.soft, m.painted);

    // The place's colour, as light on the whole body: some of it over any colour, or red cloth in cyan light is black.
    if (l.on.z > 0.0) {
        float share = 0.62 * l.on.z;
        float3 place = mix(float3(1.0), l.place.rgb, share);
        float3 there = mix(c * place, luminance(c) * place, 0.16 * share);
        // No brighter than it was: yellow cloth in cyan light glowed.
        c = there * min(luminance(c) / max(luminance(there), 1e-4), 1.05);
    }

    float open = l.on.x > 0.0 && l.on.w > 0.0 ? shadowing(s, outlines, in.position.xyz, plain) : 1.0;
    edge = float4(normalize(mix(plain, n, 0.35)), open);
    float facing = dot(n, l.light.xyz), sky = dot(n, l.up.xyz) * 0.5 + 0.5;
    float3 around = AROUND + m.soft * AROUND_SOFT;
    float3 lit = saturate((facing + around) / (1.0 + around));
    float3 form = (SKY_LEAST + SKY * sky) * open + SUN * lit * mix(open, 1.0, 0.5);
    // The mean over the side of a ball the viewer sees: a light behind the viewer is no reason to be brighter.
    form *= min(1.3, ((uint(l.up.w) & 1) == 0 ? WHOLE_FLAT : l.place.w != 0.0 ? WHOLE_WET : WHOLE) / (SKY_LEAST + SKY * (0.5 + 0.33 * l.up.z) + SUN * (0.35 + 0.39 * l.light.z)));
    if (debug == 2) return float3(open);
    if (debug == 3) c = float3(0.45);
    // The relief as a light from the side would show it, brighter on one slope as it is darker on the other: straight from
    // the front, light shows none.
    float3 total = 1.0;
    if (materials > 0.0) total *= 1.0 + (l.place.w != 0.0 ? 1.35 : 0.6) * clamp(dot(n - plain, normalize(float3(l.light.xy + 0.7 * l.up.xy, 0.05))), -0.8, 0.8);
    // Without the light at each pixel the relief still shows, by how much it changes the light.
    if (l.on.x > 0.0) total *= max(mix(float3(1.0), form, l.on.x * ((uint(l.up.w) & 1) != 0 ? 1.0 : 0.6)), 0.0);
    else if (materials > 0.0) total *= (0.6 + 0.6 * saturate((facing + AROUND) / (1.0 + AROUND)) + 0.2 * sky) / (0.6 + 0.6 * saturate((dot(plain, l.light.xyz) + AROUND) / (1.0 + AROUND)) + 0.2 * (dot(plain, l.up.xyz) * 0.5 + 0.5));
    // Light painted into the skin gives way to the light there is.
    total *= pow(1.0 + m.painted, -0.75);
    c *= held(total, luminance(c), 0.4 + 0.6 * max(l.on.x, materials));

    if (m.shine > 0.0) {
        // Rougher where the relief turns within a pixel, or it sparkles as the body moves (Kaplanyan et al. 2016).
        float bend = dot(dfdx(n), dfdx(n)) + dot(dfdy(n), dfdy(n));
        float rough = mix(0.75, l.place.w != 0.0 ? 0.24 : 0.30, m.shine);
        rough = pow(saturate(pow(rough, 4.0) + min(0.5 * bend, 0.18)), 0.25);
        float3 side = normalize(float3(s.rim_from.x, -s.rim_from.y, 0.35));
        // (Wet flesh catches more of both than a dry surface.)
        float shine = (l.place.w != 0.0 ? 1.5 : 1.0) * (2.3 * glint(n, l.light.xyz, rough) + 1.4 * glint(n, side, rough));
        // The sky in wet flesh and metal, at their edges most.
        float3 back = reflect(float3(0.0, 0.0, -1.0), n);
        shine += smoothstep(0.1, 1.0, dot(back, l.up.xyz)) * (0.03 + 0.35 * pow(1.0 - saturate(n.z), 4.0)) * (1.0 - rough);
        float3 colour = mix(float3(1.0), l.place.rgb, 0.7 * step(0.001, l.on.z));
        float3 under = pow(saturate(c), 2.2);
        colour *= mix(float3(1.0), under / max(luminance(under), 1e-3), l.place.w != 0.0 ? 0.65 : 0.85);
        c = pow(1.0 - (1.0 - under) * exp(-SHINE_MOST * (1.0 - exp(-shine * m.shine * materials * open / SHINE_MOST)) * colour), 1.0 / 2.2);
    }
    return c;
}
