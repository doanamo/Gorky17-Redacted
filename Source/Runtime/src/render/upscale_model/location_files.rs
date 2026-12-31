//! A location's pictures as the model gets them, read straight from the game's files, so that they can be made finer long before the
//! party gets there: its map and every frame of its animated scenery, the very ones `background_plane::model_sources` gives of a location loaded.
//! Nothing of the game runs for it.
//!
//! - **The map** is `background\*.jpg` or `.bkg` in dat/<location>/sprite.dat: a JPEG (jpeg.rs), or pieces in RGB 565. Its colours are the
//!   window's (`background_plane::MapColours`).
//! - **The animated scenery** is each .ba and .aba file in its other.dat. That names the sprite set (`spriteFile`, a .spr beside the map); where
//!   on the map it lies is in common's other.dat, `variables\<its name>.var` (`pos_x`, `pos_y`; one past the map's left or upper side the game
//!   puts at 0: the city's `04c_ten_door`). One that the location's .lev deletes as it starts is not there (the laboratory's `36`).
//!   Where a scriptlet the .lev starts puts one somewhere (`ABA_POS`), it is there: the lift of `04_city_elevator`, once it has come down.
//!
//! Check: `Tools/Analysis/Scripts/UpscalerAssets.py` (the pictures of the shipped list come from here), and a game that asks for one that isn't
//! in it says so (`Saves/Logs/UpscalerCache.txt`, "unlisted").

use super::every_picture::archive;
use super::tiles::Source;
use super::{Kind, finer, jpeg};
use crate::render::background_plane::MapColours;
use settings::archive::{Archive, u32_at};
use std::sync::Arc;

/// The map's name and its colours.
fn map(sprites: &mut Archive) -> Option<(String, MapColours)> {
    let names = sprites.names();
    let file = names.iter().find(|n| n.starts_with("background\\") && (n.ends_with(".bkg") || n.ends_with(".jpg")))?;
    let data = sprites.read(file).map_err(super::warn).ok()?;
    let name = file.rsplit('\\').next()?.rsplit_once('.')?.0.to_string();
    let map = if file.ends_with(".jpg") {
        let picture = jpeg::decode(&data)?;
        MapColours::of_jpeg(picture.size, picture.colours, picture.tables)
    } else {
        let (size, pixels) = pieces(&data)?;
        MapColours::of_565(size, pixels)
    };
    Some((name, map))
}

/// A .bkg's whole picture: "bkg1", 0, the pieces' count, the size, then each piece's x, y, width, height and the place of its pixels.
fn pieces(file: &[u8]) -> Option<((usize, usize), Vec<u16>)> {
    let number = |i: usize| Some(u32_at(file, 4 * i)? as usize);
    let (count, w, h) = (number(2)?, number(3)?, number(4)?);
    if !file.starts_with(b"bkg1") || w * h > 1 << 26 {
        return None;
    }
    let mut pixels = vec![0; w * h];
    for piece in 0..count {
        let at = |i: usize| number(5 + 5 * piece + i);
        let (x, y, pw, ph, data) = (at(0)?, at(1)?, at(2)?, at(3)?, at(4)?);
        let width = pw.min(w.saturating_sub(x));
        for row in 0..ph.min(h.saturating_sub(y)) {
            let values = file.get(data + 2 * row * pw..)?.get(..2 * width)?;
            for (out, v) in pixels[(y + row) * w + x..][..width].iter_mut().zip(values.as_chunks::<2>().0) {
                *out = u16::from_le_bytes(*v);
            }
        }
    }
    Some(((w, h), pixels))
}

/// What a script or a .var file sets `name` to first.
fn set_to(text: &str, name: &str) -> Option<String> {
    let value = text.lines().find_map(|line| line.trim().strip_prefix(name)?.trim_start().strip_prefix('='))?;
    Some(value.trim().trim_end_matches(';').trim_end().trim_matches('"').to_string())
}

/// Where a scriptlet puts the animated scenery `object` at last: `ABA_POS("object",x,y)`.
fn put_at(scriptlet: &str, object: &str) -> Option<[i32; 2]> {
    scriptlet.lines().rev().find_map(|line| {
        let values = line.trim().strip_prefix("ABA_POS(\"")?.strip_suffix(')')?;
        let (name, at) = values.split_once("\",")?;
        let (x, y) = at.split_once(',')?;
        name.eq_ignore_ascii_case(object).then_some([x.trim().parse().ok()?, y.trim().parse().ok()?])
    })
}

/// The map of `location` (first), then every frame of its animated scenery, those of an object as one set. None if there is no such location.
pub fn pictures(location: &str) -> Option<Vec<(Kind, String, Source, u32)>> {
    let mut sprites = archive(location, "sprite.dat")?;
    let (name, map) = map(&mut sprites)?;
    let (size, values) = (map.size(), map.values());
    let mut all = vec![(Kind::Backgrounds, name, Source { picture: values.clone(), size, part: None }, 0)];
    let (Some(mut objects), Some(mut common)) = (archive(location, "other.dat"), archive("common", "other.dat")) else { return Some(all) };
    let text = |archive: &mut Archive, name: &str| archive.read(name).ok().map(|data| data.iter().map(|b| *b as char).collect::<String>());
    let names = objects.names();
    let level = names.iter().find(|n| n.ends_with(".lev")).and_then(|n| text(&mut objects, n)).unwrap_or_default();
    let deleted = super::routes::named(&level, "DeleteObject");
    let started = super::routes::named(&level, "StartScriptlet");
    let scriptlets: Vec<String> = started.iter().filter_map(|n| text(&mut common, &format!("scriptlets\\{n}.scr"))).collect();
    for object in names.into_iter().filter(|n| n.ends_with(".ba") || n.ends_with(".aba")) {
        let mut scenery = || {
            let own = object.rsplit_once('.').map(|n| n.0).filter(|own| !deleted.iter().any(|d| d == own))?;
            let set = set_to(&text(&mut objects, &object)?, "spriteFile")?.to_lowercase();
            let place = text(&mut common, &format!("variables\\{own}.var"))?;
            let at = match scriptlets.iter().find_map(|s| put_at(s, own)) {
                Some(at) => at,
                None => [set_to(&place, "pos_x")?.parse::<i32>().ok()?.max(0), set_to(&place, "pos_y")?.parse::<i32>().ok()?.max(0)],
            };
            Some((at, crate::platform::mac::cursor::file_frames(&sprites.read(&format!("{set}.spr")).ok()?)?))
        };
        let Some((at, frames)) = scenery() else { continue };
        let number = finer::next_set();
        for frame in frames {
            let Some(colours) = map.under(&frame, at, 1) else { continue };
            let part = Some((at, (frame.width, frame.height), Arc::new(colours)));
            all.push((Kind::AnimatedScenery, crate::render::finer_frames::FRAME.into(), Source { picture: values.clone(), size, part }, number));
        }
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_is_put_together_from_its_pieces() {
        let numbers: [u32; 14] = [2, 3, 2, 0, 0, 2, 2, 60, 2, 0, 2, 2, 68, 0];
        let mut file = b"bkg1\0\0\0\0".to_vec();
        file.extend(numbers.iter().take(13).flat_map(|n| n.to_le_bytes()));
        file.extend([1u16, 2, 3, 4, 5, 6, 7, 8].iter().flat_map(|n| n.to_le_bytes()));
        // The second goes over the map's side.
        assert_eq!(pieces(&file), Some(((3, 2), vec![1, 2, 5, 3, 4, 7])));
        assert_eq!(pieces(&file[..70]), None);
    }

    #[test]
    fn a_scriptlet_tells_where_scenery_stops() {
        let scriptlet = "DELAY(1)\r\nABA_MOVE(\"winda\",289,578,2)\r\nABA_POS(\"winda\",289,578)\r\nFADE_IN";
        assert_eq!((put_at(scriptlet, "winda"), put_at(scriptlet, "gate")), (Some([289, 578]), None));
    }

    #[test]
    fn a_scripts_values_are_read() {
        let script = "function init()\r\n{\r\n    spriteFile=\"z_lata\"; \r\n    speed=0;\r\n};";
        assert_eq!((set_to(script, "spriteFile"), set_to("nameID=0\r\npos_x=-12\r\n", "pos_x"), set_to(script, "pos_x")), (Some("z_lata".into()), Some("-12".into()), None));
    }
}
