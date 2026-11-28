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

use bridge::windows::Buffer;
use bridge::windows::kernel32::{ALLOCATION_GRANULARITY, PAGE_SIZE};
use crate::platform::free_ranges::FreeRanges;
use std::collections::BTreeMap;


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
        let size = round_up(size.max(1), ALLOCATION_GRANULARITY)?;
        let base = match at {
            Some(a) => {
                let a = a & !(ALLOCATION_GRANULARITY - 1);
                self.free.take_at(a, size).then_some(a)?
            }
            None => self.free.take_best(size, ALLOCATION_GRANULARITY)?,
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
        let first = addr & !(PAGE_SIZE - 1);
        let result = region.and_then(|(_, region_end)| {
            let end = if size == 0 { region_end } else { round_up(addr.checked_add(size)?, PAGE_SIZE)? as u64 };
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

/// Resets guest memory to zero, giving whole macOS pages' RAM back (bridge::windows::memory).
fn zero(addr: u32, len: u32) {
    if let Some(memory) = Buffer::at(addr, len) {
        bridge::windows::memory::reset(memory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bridge::Var;

    /// The guest memory each test gets (so tests can run in parallel), and where they start.
    const TEST_SIZE: u32 = 16 << 20;
    const TESTS_START: u32 = 0x6000_0000;
    /// The C runtime's commit unit.
    const GROUP: u32 = 8 * PAGE_SIZE;
    /// macOS' page size on Apple Silicon (bridge::windows::memory::reset).
    const HOST_PAGE: u32 = 4 * PAGE_SIZE;

    fn regions(n: u32) -> Regions {
        static RESERVE: std::sync::Once = std::sync::Once::new();
        RESERVE.call_once(bridge::windows::memory::reserve);
        let start = TESTS_START + n * TEST_SIZE;
        Regions::new(start, start + TEST_SIZE)
    }

    fn word(address: u32) -> Var<u32> {
        bridge::windows::at(address).unwrap()
    }
    fn get32(address: u32) -> u32 {
        word(address).get()
    }
    fn set32(address: u32, value: u32) {
        word(address).set(value)
    }

    #[test]
    fn reserve_rounds_to_64k_and_reuses_released_regions() {
        let mut r = regions(0);
        let a = r.reserve(None, 16 * ALLOCATION_GRANULARITY).unwrap(); // the C runtime's 1 MB
        let b = r.reserve(None, 100).unwrap();
        assert_eq!((a % ALLOCATION_GRANULARITY, b), (0, a + 16 * ALLOCATION_GRANULARITY));
        let c = r.reserve(None, 100).unwrap();
        assert_eq!(c, b + ALLOCATION_GRANULARITY); // 100 bytes take a whole 64 KB
        assert!(r.release(a));
        assert_eq!(r.reserve(None, 0x8_0000), Some(a)); // the hole is reused
        assert_eq!(r.warnings, 0);
    }

    #[test]
    fn reserve_at_an_address() {
        let mut r = regions(1);
        let start = TESTS_START + TEST_SIZE;
        assert_eq!(r.reserve(Some(start + 2 * ALLOCATION_GRANULARITY + 1234), 0x1000), Some(start + 2 * ALLOCATION_GRANULARITY));
        assert_eq!(r.reserve(Some(start + 2 * ALLOCATION_GRANULARITY), 0x1000), None); // taken
    }

    #[test]
    fn decommitted_and_released_pages_are_zero() {
        let mut r = regions(2);
        let a = r.reserve(None, 16 * ALLOCATION_GRANULARITY).unwrap();
        // The C runtime commits 32 KB groups: group 3 of the region.
        let group = a + 3 * GROUP;
        assert_eq!(r.commit(group, GROUP), Some(group));
        set32(group, 0xdead_beef);
        set32(group + GROUP - 4, 0x1234_5678);
        set32(group + GROUP, 0x5555_5555); // the next group: must survive
        assert!(r.decommit(group, GROUP));
        assert_eq!((get32(group), get32(group + GROUP - 4), get32(group + GROUP)), (0, 0, 0x5555_5555));
        // A part of a macOS page: cleared byte by byte, neighbours kept.
        set32(a + PAGE_SIZE, 7);
        set32(a + 2 * PAGE_SIZE, 8);
        assert!(r.decommit(a + PAGE_SIZE, PAGE_SIZE));
        assert_eq!((get32(a + PAGE_SIZE), get32(a + 2 * PAGE_SIZE)), (0, 8));
        assert!(r.release(a));
        assert_eq!(get32(a + 2 * PAGE_SIZE), 0);
        assert_eq!(get32(group + GROUP), 0);
    }

    #[test]
    fn decommitted_pages_give_their_ram_back() {
        let in_ram = bridge::windows::memory::in_ram;
        let mut r = regions(4);
        let a = r.reserve(None, 0x1_0000).unwrap();
        set32(a + HOST_PAGE, 1);
        assert!(in_ram(a + HOST_PAGE));
        assert!(r.decommit(a + HOST_PAGE, HOST_PAGE)); // exactly one macOS page
        assert!(!in_ram(a + HOST_PAGE));
    }

    #[test]
    fn addresses_outside_regions_fail() {
        let mut r = regions(3);
        let a = r.reserve(None, 0x2_0000).unwrap();
        assert_eq!(r.commit(a + ALLOCATION_GRANULARITY + 15 * PAGE_SIZE, 0x2000), None); // runs past the region's end
        assert_eq!(r.commit(a - PAGE_SIZE, 0x1000), None); // before it
        assert!(!r.release(a + PAGE_SIZE)); // not its base
        assert_eq!(r.warnings, 3);
        assert!(r.decommit(a + ALLOCATION_GRANULARITY, 0)); // size 0: to the region's end
        assert!(r.release(a));
        assert!(!r.release(a)); // not twice
    }
}
