//! Regions of guest memory: VirtualAlloc and VirtualFree, and the views of mapped files
//! (MapViewOfFile, UnmapViewOfFile in files.rs).
//!
//! On Windows a region is first *reserved* (address space only, in steps of 64 KB, the
//! allocation granularity) and then *committed* page by page (4 KB) when it is used; committed
//! pages always start out as zeros. Pages can be *decommitted* again (their contents are gone)
//! and the whole region *released*. The game's C runtime does exactly this for its small-block
//! manager: it reserves 1 MB, commits and decommits 32 KB groups, and releases the region when
//! it's empty.
//!
//! How it's done here:
//! - Reserved regions are a list (base, size); free address space is a set of free ranges
//!   (free_ranges.rs), so released regions are reused.
//! - **Rule: memory that isn't committed is zero.** Decommitting or releasing resets the pages
//!   to zero right away, so committing needs no work and Windows' promise holds. Whole macOS
//!   pages (16 KB) are reset by mapping fresh pages over them, which also gives the RAM back to
//!   macOS; the rest is cleared byte by byte.
//! - Which pages are committed isn't tracked: guest memory is always usable, so touching a
//!   reserved but uncommitted page works here where Windows would stop the program.

use bridge::raw::{base, fill};
use crate::free_ranges::FreeRanges;
use std::collections::BTreeMap;
use std::ffi::c_void;

/// Windows' allocation granularity: regions start and end at multiples of it.
const GRANULARITY: u32 = 0x1_0000;
/// Windows' page size (x86): commit and decommit work in pages.
const PAGE: u32 = 0x1000;
/// macOS' page size on Apple Silicon: the unit in which pages can be replaced.
const HOST_PAGE: u32 = 0x4000;

unsafe extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut c_void;
}
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_PRIVATE: i32 = 0x0002;
const MAP_FIXED: i32 = 0x0010;
const MAP_ANON: i32 = 0x1000;

pub struct Regions {
    free: FreeRanges,
    regions: BTreeMap<u32, u32>,
    /// Problems found in the game's use of regions (addresses outside any region), for the tests.
    pub warnings: u32,
}

fn round_up(n: u32, unit: u32) -> Option<u32> {
    n.checked_add(unit - 1).map(|n| n & !(unit - 1))
}

impl Regions {
    /// Regions on guest addresses `start..end` (multiples of 64 KB).
    pub fn new(start: u32, end: u32) -> Regions {
        Regions { free: FreeRanges::new(start, end), regions: BTreeMap::new(), warnings: 0 }
    }

    /// Reserves `size` bytes (rounded up to 64 KB) anywhere, or at `at` (rounded down to 64 KB)
    /// if given. Returns the base, or None if there is no room (or `at` is taken).
    pub fn reserve(&mut self, at: Option<u32>, size: u32) -> Option<u32> {
        let size = round_up(size.max(1), GRANULARITY)?;
        let base = match at {
            Some(a) => {
                let a = a & !(GRANULARITY - 1);
                self.free.take_at(a, size).then_some(a)?
            }
            None => self.free.take_best(size, GRANULARITY)?,
        };
        self.regions.insert(base, size);
        Some(base)
    }

    /// Commits pages inside a reserved region: returns the first page's address, or None if
    /// the range doesn't lie inside one region. The pages are zero already (see the rule above).
    pub fn commit(&mut self, addr: u32, size: u32) -> Option<u32> {
        let (first, _) = self.pages_in_region(addr, size, "commit")?;
        Some(first)
    }

    /// Decommits pages inside a region: they become zero. Size 0 means to the region's end.
    pub fn decommit(&mut self, addr: u32, size: u32) -> bool {
        let Some((first, end)) = self.pages_in_region(addr, size, "decommit") else { return false };
        zero(first, end - first);
        true
    }

    /// Releases a whole region, given its base: it becomes zero and free for reuse.
    pub fn release(&mut self, base: u32) -> bool {
        let Some(size) = self.regions.remove(&base) else {
            self.warn(&format!("release of {base:#x}, which is not the start of a region"));
            return false;
        };
        zero(base, size);
        self.free.give_back(base, size);
        true
    }

    /// The pages `addr..addr + size` cover (size 0: to the region's end), if inside one region.
    fn pages_in_region(&mut self, addr: u32, size: u32, what: &str) -> Option<(u32, u32)> {
        let region = self.regions.range(..=addr).next_back().map(|(&b, &s)| (b, b as u64 + s as u64));
        let first = addr & !(PAGE - 1);
        let result = region.and_then(|(_, region_end)| {
            let end = if size == 0 { region_end } else { round_up(addr.checked_add(size)?, PAGE)? as u64 };
            (end <= region_end && end > first as u64).then_some((first, end as u32))
        });
        if result.is_none() {
            self.warn(&format!("{what} of {addr:#x} (+{size:#x}), which is not inside a reserved region"));
        }
        result
    }

    fn warn(&mut self, what: &str) {
        self.warnings += 1;
        eprintln!("gorky17: warning: virtual memory: {what}");
    }
}

/// Resets guest memory to zero: whole macOS pages get fresh pages (their RAM goes back to
/// macOS), the parts before and after are cleared.
fn zero(addr: u32, len: u32) {
    let end = addr + len;
    let (inner_start, inner_end) = (round_up(addr, HOST_PAGE).unwrap_or(end).min(end), end & !(HOST_PAGE - 1));
    if inner_end > inner_start {
        let host = unsafe { base().add(inner_start as usize) } as *mut c_void;
        let len = (inner_end - inner_start) as usize;
        let p = unsafe { mmap(host, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON | MAP_FIXED, -1, 0) };
        if p != host {
            eprintln!("gorky17: cannot reset guest memory at {inner_start:#x}");
            std::process::exit(3);
        }
        fill(addr, inner_start - addr, 0);
        fill(inner_end, end - inner_end, 0);
    } else {
        fill(addr, len, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bridge::raw::{rd32, wr32};

    /// Each test gets its own 16 MB of guest memory, so tests can run in parallel.
    fn regions(n: u32) -> Regions {
        static RESERVE: std::sync::Once = std::sync::Once::new();
        RESERVE.call_once(crate::loader::reserve_memory);
        let start = 0x6000_0000 + n * 0x0100_0000;
        Regions::new(start, start + 0x0100_0000)
    }

    #[test]
    fn reserve_rounds_to_64k_and_reuses_released_regions() {
        let mut r = regions(0);
        let a = r.reserve(None, 0x10_0000).unwrap(); // the C runtime's 1 MB
        let b = r.reserve(None, 100).unwrap();
        assert_eq!((a % GRANULARITY, b), (0, a + 0x10_0000));
        let c = r.reserve(None, 100).unwrap();
        assert_eq!(c, b + GRANULARITY); // 100 bytes take a whole 64 KB
        assert!(r.release(a));
        assert_eq!(r.reserve(None, 0x8_0000), Some(a)); // the hole is reused
        assert_eq!(r.warnings, 0);
    }

    #[test]
    fn reserve_at_an_address() {
        let mut r = regions(1);
        let start = 0x6100_0000;
        assert_eq!(r.reserve(Some(start + 0x2_1234), 0x1000), Some(start + 0x2_0000));
        assert_eq!(r.reserve(Some(start + 0x2_0000), 0x1000), None); // taken
    }

    #[test]
    fn decommitted_and_released_pages_are_zero() {
        let mut r = regions(2);
        let a = r.reserve(None, 0x10_0000).unwrap();
        // The C runtime commits 32 KB groups: group 3 of the region.
        let group = a + 3 * 0x8000;
        assert_eq!(r.commit(group, 0x8000), Some(group));
        wr32(group, 0xdead_beef);
        wr32(group + 0x7ffc, 0x1234_5678);
        wr32(group + 0x8000, 0x5555_5555); // the next group: must survive
        assert!(r.decommit(group, 0x8000));
        assert_eq!((rd32(group), rd32(group + 0x7ffc), rd32(group + 0x8000)), (0, 0, 0x5555_5555));
        // A part of a macOS page: cleared byte by byte, neighbours kept.
        wr32(a + 0x1000, 7);
        wr32(a + 0x2000, 8);
        assert!(r.decommit(a + 0x1000, 0x1000));
        assert_eq!((rd32(a + 0x1000), rd32(a + 0x2000)), (0, 8));
        assert!(r.release(a));
        assert_eq!(rd32(a + 0x2000), 0);
        assert_eq!(rd32(group + 0x8000), 0);
    }

    #[test]
    fn decommitted_pages_give_their_ram_back() {
        unsafe extern "C" {
            fn mincore(addr: *const c_void, len: usize, vec: *mut i8) -> i32;
        }
        let in_ram = |a: u32| {
            let mut v = 0i8;
            assert_eq!(unsafe { mincore(base().add(a as usize) as *const c_void, HOST_PAGE as usize, &mut v) }, 0);
            v & 1 != 0
        };
        let mut r = regions(4);
        let a = r.reserve(None, 0x1_0000).unwrap();
        wr32(a + 0x4000, 1);
        assert!(in_ram(a + 0x4000));
        assert!(r.decommit(a + 0x4000, 0x4000)); // exactly one macOS page
        assert!(!in_ram(a + 0x4000));
    }

    #[test]
    fn addresses_outside_regions_fail() {
        let mut r = regions(3);
        let a = r.reserve(None, 0x2_0000).unwrap();
        assert_eq!(r.commit(a + 0x1_f000, 0x2000), None); // runs past the region's end
        assert_eq!(r.commit(a - 0x1000, 0x1000), None); // before it
        assert!(!r.release(a + 0x1000)); // not its base
        assert_eq!(r.warnings, 3);
        assert!(r.decommit(a + 0x1_0000, 0)); // size 0: to the region's end
        assert!(r.release(a));
        assert!(!r.release(a)); // not twice
    }
}
