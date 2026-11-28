//! Free space in a range of guest memory: the bookkeeping shared by the heap (heap.rs) and the
//! regions of VirtualAlloc (virtual_memory.rs).
//!
//! The free ranges are kept twice: by address (to merge neighbours when space is given back,
//! "coalescing") and by size (to find the smallest range that fits, "best fit"). Both are
//! ordered sets, so every operation is a few lookups. Nothing is stored in guest memory.

use std::collections::{BTreeMap, BTreeSet};

pub struct FreeRanges {
    by_addr: BTreeMap<u32, u32>,
    by_size: BTreeSet<(u32, u32)>,
}

impl FreeRanges {
    /// Everything in `start..end` is free.
    pub fn new(start: u32, end: u32) -> FreeRanges {
        let mut f = FreeRanges { by_addr: BTreeMap::new(), by_size: BTreeSet::new() };
        f.give_back(start, end - start);
        f
    }

    /// Takes `len` bytes from the smallest free range that has room for them, starting at a
    /// multiple of `align` (a power of two). Returns their start, or None if no range fits.
    pub fn take_best(&mut self, len: u32, align: u32) -> Option<u32> {
        let found = self.by_size.range((len, 0)..).find_map(|&(size, start)| {
            let aligned = start.checked_add(align - 1)? & !(align - 1);
            (aligned as u64 + len as u64 <= start as u64 + size as u64).then_some(aligned)
        })?;
        self.take_at(found, len).then_some(found)
    }

    /// Takes exactly `addr..addr + len` if all of it is free. False (nothing taken) otherwise.
    pub fn take_at(&mut self, addr: u32, len: u32) -> bool {
        let Some((&start, &size)) = self.by_addr.range(..=addr).next_back() else { return false };
        let (end, want_end) = (start as u64 + size as u64, addr as u64 + len as u64);
        if want_end > end {
            return false;
        }
        self.remove(start, size);
        if addr > start {
            self.insert(start, addr - start);
        }
        if want_end < end {
            self.insert(want_end as u32, (end - want_end) as u32);
        }
        true
    }

    /// Gives `start..start + len` back, merged with free neighbours on both sides.
    pub fn give_back(&mut self, mut start: u32, mut len: u32) {
        if let Some((&before, &before_len)) = self.by_addr.range(..start).next_back() {
            if before + before_len == start {
                self.remove(before, before_len);
                start = before;
                len += before_len;
            }
        }
        if let Some(&after_len) = self.by_addr.get(&(start + len)) {
            self.remove(start + len, after_len);
            len += after_len;
        }
        self.insert(start, len);
    }

    fn insert(&mut self, start: u32, len: u32) {
        self.by_addr.insert(start, len);
        self.by_size.insert((len, start));
    }

    fn remove(&mut self, start: u32, len: u32) {
        self.by_addr.remove(&start);
        self.by_size.remove(&(len, start));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_fit_alignment_and_merging() {
        let mut f = FreeRanges::new(0x1000, 0x9000);
        assert_eq!(f.take_best(0x100, 0x10), Some(0x1000));
        assert_eq!(f.take_best(0x100, 0x1000), Some(0x2000)); // aligned start, gap before stays free
        assert!(f.take_at(0x1100, 0x100)); // the gap is still free
        assert!(!f.take_at(0x1100, 0x100)); // not twice
        f.give_back(0x1000, 0x100);
        f.give_back(0x1100, 0x100);
        f.give_back(0x2000, 0x100); // everything merges back into one range
        assert_eq!(f.take_best(0x8000, 0x1000), Some(0x1000));
        assert_eq!(f.take_best(1, 1), None);
    }
}
