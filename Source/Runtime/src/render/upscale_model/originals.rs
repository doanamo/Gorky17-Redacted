//! The locations' pictures as the model gets them, kept in the cache's folder `Originals`, a file a location: its map and
//! every frame of its animated scenery. Only the game's own code can make them, with the location loaded; kept, they can
//! be made finer long before the player gets there (from_launch.rs). Written by the run that lists all pictures
//! (every_picture.rs), and only right for the settings its list is for.
//!
//! The file: `MAGIC`, then for each picture 5 numbers of 4 bytes (x, y, its set, its name's length, its data's), the
//! name and the data (cache.rs, `pack`). The first is the map, the others are parts of it.

use super::tiles::Source;
use super::{Kind, cache, finer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAGIC: [u8; 4] = *b"G17O";

fn file(cache: &Path, location: &str) -> PathBuf {
    cache.join(settings::upscaler::ORIGINALS).join(format!("{location}.{}", settings::upscaler::ORIGINAL))
}

pub fn are_there(cache: &Path, location: &str) -> bool {
    file(cache, location).is_file()
}

type Pictures = Vec<(Kind, String, Source, u32)>;

/// Keeps a location's pictures (`background_plane::model_sources`).
pub fn write(cache: &Path, location: &str, pictures: &Pictures) -> std::io::Result<()> {
    let mut bytes = MAGIC.to_vec();
    for (_, name, source, set) in pictures {
        let (at, size, colours) = source.part.as_ref().map_or(([0; 2], source.size, &source.picture), |(at, size, colours)| (*at, *size, colours));
        let data = cache::pack(size, colours);
        for n in [at[0] as u32, at[1] as u32, *set, name.len() as u32, data.len() as u32] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(name.as_bytes());
        bytes.extend(data);
    }
    cache::write(&file(cache, location), &bytes)
}

/// A location's pictures, their sets numbered anew. None if they aren't there, or damaged: the file is removed then.
pub fn read(cache: &Path, location: &str) -> Option<Pictures> {
    let file = file(cache, location);
    let bytes = std::fs::read(&file).ok()?;
    let pictures = parse(&bytes);
    if pictures.is_none() {
        super::warn(format!("{} is damaged: made again at the next start", file.display()));
        let _ = std::fs::remove_file(&file);
    }
    pictures
}

fn parse(bytes: &[u8]) -> Option<Pictures> {
    let mut rest = bytes.strip_prefix(&MAGIC)?;
    let mut take = |n: usize| {
        let (taken, after) = rest.split_at_checked(n)?;
        rest = after;
        Some(taken)
    };
    let mut map: Option<((usize, usize), Arc<Vec<u32>>)> = None;
    let mut sets = HashMap::new();
    let mut all = Pictures::new();
    while let Some(numbers) = take(20) {
        let n: Vec<u32> = numbers.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
        let name = String::from_utf8(take(n[3] as usize)?.to_vec()).ok()?;
        let (size, colours) = cache::unpack(take(n[4] as usize)?)?;
        let colours = Arc::new(colours);
        all.push(match &map {
            None => {
                map = Some((size, colours.clone()));
                (Kind::Backgrounds, name, Source { picture: colours, size, part: None }, 0)
            }
            Some((whole, picture)) => {
                let set = *sets.entry(n[2]).or_insert_with(finer::next_set);
                (Kind::AnimatedScenery, name, Source { picture: picture.clone(), size: *whole, part: Some(([n[0] as i32, n[1] as i32], size, colours)) }, set)
            }
        });
    }
    // Cut short within a picture's numbers.
    (rest.is_empty() && map.is_some()).then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_location_comes_back_as_it_was() {
        let colours = |n: usize, by: u32| Arc::new((0..n).map(|i| 0xff00_0000 | (i as u32).wrapping_mul(by) & 0xff_ffff).collect::<Vec<u32>>());
        let map = colours(150 * 70, 0x01_0305);
        let frame = Source { picture: map.clone(), size: (150, 70), part: Some(([-3, 12], (20, 30), colours(600, 77))) };
        let pictures = vec![(Kind::Backgrounds, "01_port".to_string(), Source { picture: map, size: (150, 70), part: None }, 0), (Kind::AnimatedScenery, "frame".to_string(), frame, 5)];
        let folder = std::env::temp_dir().join(format!("originals-test-{}", std::process::id()));
        write(&folder, "01_port", &pictures).unwrap();
        let (there, back) = (are_there(&folder, "01_port"), read(&folder, "01_port").unwrap());
        let bytes = std::fs::read(file(&folder, "01_port")).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(there && back.len() == 2);
        for (a, b) in pictures.iter().zip(&back) {
            assert_eq!((a.0, &a.1, a.2.size, &a.2.picture, &a.2.part), (b.0, &b.1, b.2.size, &b.2.picture, &b.2.part));
        }
        assert!(parse(&bytes[..bytes.len() - 9]).is_none(), "cut short");
    }
}
