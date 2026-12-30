//! What the models' skins are made of (`--no-model-materials`; `Runtime/Models.md`, "Materials"): the game has one
//! small picture for each, with folds, ribs and highlights painted in. From that picture's own colours
//! `make` works out how the surface leans at each texel and how it takes the light, for the shader
//! (model_light.metal): cloth is rough with a fine grain, skin smooth, leather and metal shine, and the
//! monsters' flesh is deeply modelled and wet.
//!
//! No game file is copied or changed: the maps are made as a skin is first drawn, and only what a skin is
//! (`SKINS`, chosen by eye from `ListSkins.py --pictures`) is kept here.

/// What most of a skin is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// People's clothes.
    Cloth,
    /// Monsters: flesh, bone and metal, told apart by their colours.
    Flesh,
    /// All else: weapons, crates, barrels.
    Thing,
}

/// What a part of a person's skin is instead.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// Bare skin, where the colours are skin's: the hair and the collar around a face stay cloth.
    Bare,
    Leather,
}

type Rect = [u16; 4];

/// The bodies' skins by the names of their files, and the parts of them that are something else (left, top, right,
/// bottom, in texels). What is not here is a `Thing`.
const SKINS: &[(&str, Kind, &[(Part, Rect)])] = &[
    ("sullivan.3df", Kind::Cloth, &[(Part::Leather, [2, 27, 110, 224]), (Part::Leather, [163, 88, 256, 182]), (Part::Bare, [104, 2, 160, 48]), (Part::Bare, [128, 182, 256, 240]), (Part::Bare, [48, 106, 74, 128])]),
    ("owicz.3df", Kind::Cloth, &[(Part::Bare, [104, 2, 160, 50]), (Part::Bare, [130, 182, 256, 240])]),
    ("trantin.3df", Kind::Cloth, &[(Part::Bare, [185, 24, 256, 168]), (Part::Bare, [48, 60, 100, 122])]),
    ("ann.3df", Kind::Cloth, &[(Part::Bare, [112, 2, 256, 90]), (Part::Bare, [26, 96, 80, 144]), (Part::Bare, [108, 84, 176, 256])]),
    ("mac_fadden.3df", Kind::Cloth, &[(Part::Bare, [178, 116, 256, 246]), (Part::Bare, [26, 74, 70, 93]), (Part::Bare, [169, 78, 228, 118]), (Part::Bare, [98, 108, 173, 126]), (Part::Bare, [14, 162, 94, 180]), (Part::Bare, [112, 184, 156, 246])]),
    ("bacon.3df", Kind::Cloth, &[(Part::Bare, [104, 4, 163, 47]), (Part::Bare, [130, 182, 256, 256])]),
    ("lamar.3df", Kind::Cloth, &[(Part::Leather, [0, 50, 156, 256]), (Part::Leather, [156, 130, 256, 256]), (Part::Bare, [24, 0, 140, 58]), (Part::Bare, [156, 48, 200, 72])]),
    ("kozow.3df", Kind::Cloth, &[(Part::Bare, [104, 4, 161, 47]), (Part::Bare, [130, 186, 256, 256])]),
    ("cpt.3df", Kind::Cloth, &[(Part::Bare, [86, 26, 256, 92]), (Part::Bare, [34, 96, 75, 160]), (Part::Bare, [206, 168, 256, 256])]),
    ("bt.3df", Kind::Cloth, &[(Part::Bare, [102, 2, 164, 54]), (Part::Bare, [130, 188, 256, 256])]),
    ("nato.3df", Kind::Cloth, &[(Part::Bare, [206, 168, 256, 256]), (Part::Bare, [134, 40, 212, 66])]),
    ("specnaz.3df", Kind::Cloth, &[(Part::Bare, [206, 168, 256, 256]), (Part::Bare, [134, 40, 212, 66])]),
    ("thiefa.3df", Kind::Cloth, &[(Part::Leather, [0, 86, 206, 256]), (Part::Bare, [44, 26, 156, 62]), (Part::Bare, [2, 0, 48, 58])]),
    ("thiefb.3df", Kind::Cloth, &[(Part::Leather, [0, 98, 90, 256]), (Part::Bare, [153, 0, 256, 52]), (Part::Bare, [153, 48, 194, 82])]),
    ("child.3df", Kind::Cloth, &[(Part::Bare, [40, 14, 140, 84]), (Part::Bare, [194, 96, 256, 187]), (Part::Bare, [108, 196, 172, 256]), (Part::Bare, [128, 130, 190, 194])]),
    ("denat.3df", Kind::Cloth, &[]),
    ("trupiarka.3df", Kind::Cloth, &[]),
    ("trup1.3df", Kind::Flesh, &[]),
    ("trup_wyzarty.3df", Kind::Flesh, &[]),
    ("babcia.3df", Kind::Flesh, &[]),
    ("blank.3df", Kind::Flesh, &[]),
    ("cripple.3df", Kind::Flesh, &[]),
    ("cutter_pill.3df", Kind::Flesh, &[]),
    ("fang_poprawiany.3df", Kind::Flesh, &[]),
    ("fangtyl.3df", Kind::Flesh, &[]),
    ("fatman4.3df", Kind::Flesh, &[]),
    ("garcia.3df", Kind::Flesh, &[]),
    ("grandmashandtxt.3df", Kind::Flesh, &[]),
    ("guard.3df", Kind::Flesh, &[]),
    ("harvester.3df", Kind::Flesh, &[]),
    ("haund.3df", Kind::Flesh, &[]),
    ("hornet.3df", Kind::Flesh, &[]),
    ("incubus5.3df", Kind::Flesh, &[]),
    ("inv.3df", Kind::Flesh, &[]),
    ("jet_elmer.3df", Kind::Flesh, &[]),
    ("judge_kula_ok.3df", Kind::Flesh, &[]),
    ("judge_man.3df", Kind::Flesh, &[]),
    ("judge_rob.3df", Kind::Flesh, &[]),
    ("lilith.3df", Kind::Flesh, &[]),
    ("lucy.3df", Kind::Flesh, &[]),
    ("medusa.3df", Kind::Flesh, &[]),
    ("mess.3df", Kind::Flesh, &[]),
    ("mozg.3df", Kind::Flesh, &[]),
    ("nails.3df", Kind::Flesh, &[]),
    ("neddle2.3df", Kind::Flesh, &[]),
    ("paingod.3df", Kind::Flesh, &[]),
    ("puppet2.3df", Kind::Flesh, &[]),
    ("rc-28w.3df", Kind::Flesh, &[]),
    ("reverend_insect3.3df", Kind::Flesh, &[]),
    ("schizo2.3df", Kind::Flesh, &[]),
    ("sfinks.3df", Kind::Flesh, &[]),
    ("shoggoth3.3df", Kind::Flesh, &[]),
    ("sinnerr.3df", Kind::Flesh, &[]),
    ("sisters4.3df", Kind::Flesh, &[]),
    ("smoke_rider_pilots.3df", Kind::Flesh, &[]),
    ("smoke_rider_pilots_2.3df", Kind::Flesh, &[]),
    ("squeaker.3df", Kind::Flesh, &[]),
    ("sriders2.3df", Kind::Flesh, &[]),
    ("stiner_1.3df", Kind::Flesh, &[]),
    ("wnuczek.3df", Kind::Flesh, &[]),
];

/// A skin's maps, texel for texel.
pub struct Maps {
    /// How the surface leans along the texture's two sides: height per length, -2 to 2 as -127 to 127.
    pub slopes: Vec<[i8; 2]>,
    /// How much it shines, how soft it is (light goes into skin and flesh), how much brighter it is painted than
    /// what is around it, and how much grain it has.
    pub surface: Vec<[u8; 4]>,
}

/// The widths (texels) whose differences are the relief: painted light and dark of each size stand for hills as wide.
/// Finer than the first is the picture's dither.
const WIDTHS: [f32; 4] = [0.8, 2.0, 5.0, 12.0];

/// How a kind's or a part's surface is.
struct Surface {
    /// How much of each size's relief it has.
    relief: [f32; 3],
    shine: f32,
    soft: f32,
    /// How much of the highlights painted in is taken back.
    painted: f32,
    grain: f32,
}

const CLOTH: Surface = Surface { relief: [0.7, 0.7, 0.3], shine: 0.06, soft: 0.0, painted: 0.7, grain: 1.0 };
const LEATHER: Surface = Surface { relief: [1.4, 1.6, 0.7], shine: 0.7, soft: 0.0, painted: 0.2, grain: 0.35 };
const BARE: Surface = Surface { relief: [0.0, 0.15, 0.15], shine: 0.3, soft: 0.6, painted: 0.4, grain: 0.0 };
const THING: Surface = Surface { relief: [0.5, 0.4, 0.1], shine: 0.45, soft: 0.0, painted: 0.4, grain: 0.0 };
const FLESH: Surface = Surface { relief: [1.5, 2.2, 1.5], shine: 0.75, soft: 0.6, painted: 0.4, grain: 0.0 };
/// The monsters' raw meat, and their bones, shells and metal.
const MEAT: Surface = Surface { relief: [1.7, 2.4, 1.6], shine: 1.0, soft: 0.8, painted: 0.3, grain: 0.0 };
const BONE: Surface = Surface { relief: [1.5, 2.2, 1.5], shine: 0.85, soft: 0.1, painted: 0.35, grain: 0.0 };

impl Surface {
    fn toward(&self, to: &Surface, share: f32) -> Surface {
        let mix = |a: f32, b: f32| a + (b - a) * share;
        Surface { relief: std::array::from_fn(|i| mix(self.relief[i], to.relief[i])), shine: mix(self.shine, to.shine), soft: mix(self.soft, to.soft), painted: mix(self.painted, to.painted), grain: mix(self.grain, to.grain) }
    }
}

/// What the skin in the file `name` is.
pub fn kind(name: &str) -> Kind {
    skin(name).0
}

fn skin(name: &str) -> (Kind, &'static [(Part, Rect)]) {
    let name = name.rsplit('\\').next().unwrap_or(name);
    SKINS.iter().find(|s| s.0.eq_ignore_ascii_case(name)).map_or((Kind::Thing, &[]), |s| (s.1, s.2))
}

fn ramp(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// The surface at a texel: `colour` there without the dither.
fn surface(name: &str, [x, y]: [usize; 2], colour: [f32; 3]) -> Surface {
    let (kind, parts) = skin(name);
    let [r, g, b] = colour;
    let most = r.max(g).max(b);
    match kind {
        Kind::Thing => THING,
        Kind::Cloth => {
            let mut s = CLOTH;
            for (part, [left, top, right, bottom]) in parts {
                if !(*left as usize..*right as usize).contains(&x) || !(*top as usize..*bottom as usize).contains(&y) {
                    continue;
                }
                s = match part {
                    Part::Leather => LEATHER,
                    // Reddish, not too rich, and not dark: beards, brows, eyes and caps are none.
                    Part::Bare => s.toward(&BARE, ramp(0.16, 0.3, most) * ramp(0.05, 0.14, (r - b) / most.max(0.01)) * ramp(-0.02, 0.03, r - g)),
                };
            }
            s
        }
        Kind::Flesh => {
            let grey = 1.0 - ramp(0.1, 0.28, (most - r.min(g).min(b)) / most.max(0.05));
            let red = ramp(0.25, 0.5, (r - g.max(b)) / most.max(0.05)) * ramp(0.12, 0.3, r);
            FLESH.toward(&BONE, grey).toward(&MEAT, red)
        }
    }
}

/// Which texels no face shows: what is joined to the picture's border in its flat ground's colour (white, black or
/// the most common one). The edge to it is no relief.
fn painted(texels: &[[f32; 3]], w: usize, h: usize) -> Vec<bool> {
    let mut counts = std::collections::HashMap::new();
    let key = |c: &[f32; 3]| c.map(|v| (v * 31.0) as u8);
    for c in texels {
        *counts.entry(key(c)).or_insert(0u32) += 1;
    }
    let common = counts.iter().max_by_key(|(k, n)| (**n, **k)).map(|(k, _)| k.map(|v| (v as f32 + 0.5) / 31.0)).unwrap_or_default();
    let ground = |c: &[f32; 3]| c.iter().all(|v| *v > 0.86) || c.iter().all(|v| *v < 0.03) || (0..3).all(|k| (c[k] - common[k]).abs() < 0.05);
    let mut shown = vec![true; w * h];
    let mut open: Vec<usize> = (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1])).collect();
    while let Some(i) = open.pop() {
        if shown[i] && ground(&texels[i]) {
            shown[i] = false;
            let (x, y) = (i % w, i / w);
            open.extend([(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten());
        }
    }
    shown
}

/// `values` blurred by a Gaussian `width` texels wide, of the texels `shown` alone.
fn blurred<const N: usize>(values: &[[f32; N]], shown: &[bool], w: usize, h: usize, width: f32) -> Vec<[f32; N]> {
    let reach = (width * 2.5).ceil() as i32;
    let weights: Vec<f32> = (-reach..=reach).map(|i| (-0.5 * (i as f32 / width).powi(2)).exp()).collect();
    let mut from: Vec<([f32; N], f32)> = values.iter().zip(shown).map(|(v, s)| if *s { (*v, 1.0) } else { ([0.0; N], 0.0) }).collect();
    for down in [false, true] {
        from = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let mut sum = ([0.0; N], 0.0);
            for (k, weight) in (-reach..=reach).zip(&weights) {
                let (x, y) = if down { (x, y + k) } else { (x + k, y) };
                if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                    let (v, share) = &from[y as usize * w + x as usize];
                    (0..N).for_each(|c| sum.0[c] += weight * v[c]);
                    sum.1 += weight * share;
                }
            }
            sum
        }).collect();
    }
    from.iter().map(|(v, share)| v.map(|v| v / share.max(1e-6))).collect()
}

/// The maps of the skin in the file `name`, its colours 0xAARRGGBB.
pub fn make(name: &str, texels: &[u32], (w, h): (usize, usize)) -> Maps {
    let colours: Vec<[f32; 3]> = texels.iter().map(|t| [16, 8, 0].map(|s| (t >> s & 0xff) as f32 / 255.0)).collect();
    let shown = painted(&colours, w, h);
    let calm = blurred(&colours, &shown, w, h, WIDTHS[0]);
    let light: Vec<[f32; 1]> = colours.iter().map(|c| [luminance(*c)]).collect();
    let [fine, middle, broad, all] = WIDTHS.map(|width| blurred(&light, &shown, w, h, width));
    let surfaces: Vec<Surface> = (0..w * h).map(|i| surface(name, [i % w, i / w], calm[i])).collect();
    let height: Vec<f32> = (0..w * h).map(|i| {
        let steps = [fine[i][0] - middle[i][0], middle[i][0] - broad[i][0], broad[i][0] - all[i][0]];
        (0..3).map(|k| surfaces[i].relief[k] * WIDTHS[k + 1] * steps[k]).sum()
    }).collect();
    let slopes = (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        let across = |a: usize, b: usize| if shown[a] && shown[b] && shown[i] { (height[b] - height[a]) / 2.0 } else { 0.0 };
        let s = [if x > 0 && x + 1 < w { across(i - 1, i + 1) } else { 0.0 }, if y > 0 && y + 1 < h { across(i - w, i + w) } else { 0.0 }];
        // Steep ones held back: a hard painted line is no wall.
        let less = (1.0 + (s[0] * s[0] + s[1] * s[1]) / 0.8).sqrt();
        s.map(|v| (v / less * 63.5).round() as i8)
    }).collect();
    let surface = (0..w * h).map(|i| {
        let s = &surfaces[i];
        let over = (fine[i][0] / (broad[i][0].max(0.03) * 1.12) - 1.0).clamp(0.0, 1.0);
        // The dark between is deep in, where little light gets to shine.
        let shine = s.shine * (0.55 + 0.45 * ramp(0.03, 0.25, fine[i][0]));
        [shine, s.soft, over * s.painted, s.grain].map(|v| (v * 255.0).round() as u8)
    }).collect();
    Maps { slopes, surface }
}

/// The next smaller picture of a map: each four texels' mean.
pub fn halved<T: Copy, const N: usize>(from: &[[T; N]], (w, h): (usize, usize), mean: impl Fn([T; 4]) -> T) -> Vec<[T; N]> {
    let (half_w, half_h) = ((w / 2).max(1), (h / 2).max(1));
    (0..half_w * half_h).map(|i| {
        let (x, y) = (i % half_w * 2, i / half_w * 2);
        let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|(x, y)| from[y.min(h - 1) * w + x.min(w - 1)]);
        std::array::from_fn(|c| mean(four.map(|t| t[c])))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(v: f32) -> u32 {
        0xff00_0000 | (v * 255.0) as u32 * 0x01_0101
    }

    /// A painted ridge leans to both sides, and flat paint not at all.
    #[test]
    fn painted_ridges_are_relief() {
        let ridge: Vec<u32> = (0..64 * 64).map(|i| grey(0.4 + 0.3 * (-((i % 64) as f32 - 32.0).powi(2) / 18.0).exp())).collect();
        let maps = make("garcia.3df", &ridge, (64, 64));
        let at = |x: usize| maps.slopes[32 * 64 + x];
        assert!(at(28)[0] > 5 && at(36)[0] < -5, "{:?} {:?}", at(28), at(36));
        assert_eq!(at(32)[1], 0);
        let flat = make("garcia.3df", &vec![grey(0.5); 64 * 64], (64, 64));
        assert!(flat.slopes.iter().all(|s| *s == [0, 0]));
    }

    /// The edge of the picture's empty ground is no relief.
    #[test]
    fn the_empty_ground_has_no_edge() {
        let island: Vec<u32> = (0..64 * 64).map(|i| if (16..48).contains(&(i % 64)) && (16..48).contains(&(i / 64)) { grey(0.4) } else { grey(1.0) }).collect();
        assert!(make("garcia.3df", &island, (64, 64)).slopes.iter().all(|s| *s == [0, 0]));
    }

    /// Faces stay smooth, the cloth beside them does not, and raw meat is the wettest.
    #[test]
    fn each_part_is_its_own_material() {
        let skin = make("sullivan.3df", &vec![0xffc0_8050; 256 * 256], (256, 256)).surface;
        let (face, trousers) = (skin[210 * 256 + 190], skin[40 * 256 + 200]);
        assert!(face[3] < 40 && trousers[3] > 200 && face[1] > 120, "{face:?} {trousers:?}");
        let shine = |colour: [f32; 3]| surface("garcia.3df", [0, 0], colour).shine;
        let (meat, bone, hide) = (shine([0.63, 0.13, 0.1]), shine([0.5; 3]), shine([0.5, 0.38, 0.25]));
        assert!(meat > bone && bone > hide, "{meat} {bone} {hide}");
        assert_eq!(kind("gfx_3d\\textures\\Garcia.3df"), Kind::Flesh);
    }
}
