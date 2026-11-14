//! The Windows heap (HeapCreate, HeapAlloc, HeapFree, HeapReAlloc, HeapSize, HeapDestroy) on a
//! range of guest memory. Its only caller is the game's C runtime (malloc, free, realloc and its
//! small-block manager), so this is where every large allocation of the game ends up.
//!
//! How it works:
//! - **Free space** is a set of free ranges, kept twice: by address (to merge neighbours when a
//!   block is freed, "coalescing") and by size (to find the smallest range that fits, "best
//!   fit"). Both are ordered sets, so every operation is a few lookups.
//! - **The bookkeeping lives here in Rust**, not in guest memory: a game bug that writes past a
//!   block can't damage the allocator (on Windows it would hit the next block's header).
//! - **Each block has slack after it**: its size rounded up to 16, plus 16 bytes (about what a
//!   Windows block header takes). The slack is filled with a marker byte; if the marker has
//!   changed when the block is freed or resized, the game wrote past the end: a warning, since
//!   Windows wouldn't notice either (a find for PROJECT.md's known bugs).
//! - Blocks are 16-byte aligned (Windows guarantees 8). A reused block keeps its old contents
//!   unless HEAP_ZERO_MEMORY asks for zeros, as on Windows; never-used guest memory is zero.
//!
//! Several heaps (HeapCreate) share one range; each block remembers its heap, so HeapDestroy
//! frees exactly that heap's blocks. Owner 0 is the runtime itself (strings it hands the game).

use crate::cpu::{copy, fill, rd8};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const ALIGN: u32 = 16;
/// Bytes after every block, beyond its rounded size: room for small overruns, checked on free.
const SLACK: u32 = 16;
/// What the slack is filled with (MSVC's debug heap uses the same "no man's land" byte).
const MARKER: u8 = 0xfd;
/// Handles of heaps made by HeapCreate: FIRST_HANDLE, FIRST_HANDLE + HANDLE_STEP, ...
const FIRST_HANDLE: u32 = 0x00a0_0000;
const HANDLE_STEP: u32 = 0x1000;

struct Block {
    size: u32,
    footprint: u32,
    owner: u32,
}

pub struct Heap {
    free_by_addr: BTreeMap<u32, u32>,
    free_by_size: BTreeSet<(u32, u32)>,
    blocks: HashMap<u32, Block>,
    heaps: Vec<u32>,
    next_handle: u32,
    /// Problems found in the game's use of the heap (overruns, unknown blocks), for the tests.
    pub warnings: u32,
}

/// Space a block of `size` bytes takes: rounded up to 16, plus the slack. None if too big.
fn footprint(size: u32) -> Option<u32> {
    size.checked_add(ALIGN - 1).map(|s| s & !(ALIGN - 1)).and_then(|s| s.checked_add(SLACK))
}

impl Heap {
    /// A heap on guest addresses `start..end` (both 16-byte aligned).
    pub fn new(start: u32, end: u32) -> Heap {
        let mut h = Heap {
            free_by_addr: BTreeMap::new(),
            free_by_size: BTreeSet::new(),
            blocks: HashMap::new(),
            heaps: Vec::new(),
            next_handle: FIRST_HANDLE,
            warnings: 0,
        };
        h.add_free(start, end - start);
        h
    }

    /// HeapCreate: a new heap handle.
    pub fn create(&mut self) -> u32 {
        let handle = self.next_handle;
        self.next_handle += HANDLE_STEP;
        self.heaps.push(handle);
        handle
    }

    /// HeapDestroy: frees every block of the heap. False for an unknown handle.
    pub fn destroy(&mut self, handle: u32) -> bool {
        let Some(i) = self.heaps.iter().position(|&h| h == handle) else {
            self.warn(&format!("HeapDestroy of an unknown heap {handle:#x}"));
            return false;
        };
        self.heaps.remove(i);
        let mine: Vec<u32> = self.blocks.iter().filter(|(_, b)| b.owner == handle).map(|(&p, _)| p).collect();
        for p in mine {
            self.free(p);
        }
        true
    }

    /// HeapAlloc: a new block of `size` bytes owned by heap `owner`, or None if nothing fits.
    pub fn alloc(&mut self, owner: u32, size: u32, zero: bool) -> Option<u32> {
        let need = footprint(size)?;
        let &(len, start) = self.free_by_size.range((need, 0)..).next()?;
        self.take_free(start, len);
        if len > need {
            self.add_free(start + need, len - need);
        }
        self.blocks.insert(start, Block { size, footprint: need, owner });
        if zero {
            fill(start, size, 0);
        }
        fill(start + size, need - size, MARKER);
        Some(start)
    }

    /// HeapFree. False (and a warning) if `p` is not a block.
    pub fn free(&mut self, p: u32) -> bool {
        let Some(b) = self.blocks.remove(&p) else {
            if p != 0 {
                self.warn(&format!("HeapFree of {p:#x}, which is not a heap block"));
            }
            return false;
        };
        self.check_slack(p, &b);
        self.add_free(p, b.footprint);
        true
    }

    /// HeapSize: the size asked for when the block was made or last resized.
    pub fn size(&mut self, p: u32) -> Option<u32> {
        let size = self.blocks.get(&p).map(|b| b.size);
        if size.is_none() {
            self.warn(&format!("HeapSize of {p:#x}, which is not a heap block"));
        }
        size
    }

    /// HeapReAlloc: resizes in place when it can (shrinking, or growing into free space right
    /// after the block); otherwise moves the block, unless `in_place_only`. The contents up to
    /// the smaller size are kept; with `zero` the added bytes are zeroed.
    pub fn realloc(&mut self, p: u32, size: u32, zero: bool, in_place_only: bool) -> Option<u32> {
        let Some(b) = self.blocks.get(&p) else {
            self.warn(&format!("HeapReAlloc of {p:#x}, which is not a heap block"));
            return None;
        };
        let (old_size, old_footprint, owner) = (b.size, b.footprint, b.owner);
        self.check_slack(p, &Block { size: old_size, footprint: old_footprint, owner });
        let need = footprint(size)?;
        if need > old_footprint {
            let end = p + old_footprint;
            let extra = need - old_footprint;
            match self.free_by_addr.get(&end) {
                Some(&len) if len >= extra => {
                    self.take_free(end, len);
                    if len > extra {
                        self.add_free(end + extra, len - extra);
                    }
                }
                _ if in_place_only => return None,
                _ => {
                    let q = self.alloc(owner, size, false)?;
                    copy(q, p, old_size.min(size));
                    if zero && size > old_size {
                        fill(q + old_size, size - old_size, 0);
                    }
                    let old = self.blocks.remove(&p).unwrap();
                    self.add_free(p, old.footprint);
                    return Some(q);
                }
            }
        } else if need < old_footprint {
            self.add_free(p + need, old_footprint - need);
        }
        if zero && size > old_size {
            fill(p + old_size, size - old_size, 0);
        }
        self.blocks.insert(p, Block { size, footprint: need, owner });
        fill(p + size, need - size, MARKER);
        Some(p)
    }

    /// Blocks in use and the bytes they asked for.
    pub fn in_use(&self) -> (usize, u64) {
        (self.blocks.len(), self.blocks.values().map(|b| b.size as u64).sum())
    }

    fn check_slack(&mut self, p: u32, b: &Block) {
        if (b.size..b.footprint).any(|i| rd8(p + i) != MARKER) {
            self.warn(&format!("the game wrote past the end of heap block {p:#x} (size {})", b.size));
        }
    }

    fn warn(&mut self, what: &str) {
        self.warnings += 1;
        eprintln!("gorky17: warning: heap: {what}");
    }

    /// Adds a free range, merged with free neighbours on both sides.
    fn add_free(&mut self, mut start: u32, mut len: u32) {
        if let Some((&before, &before_len)) = self.free_by_addr.range(..start).next_back() {
            if before + before_len == start {
                self.take_free(before, before_len);
                start = before;
                len += before_len;
            }
        }
        if let Some(&after_len) = self.free_by_addr.get(&(start + len)) {
            self.take_free(start + len, after_len);
            len += after_len;
        }
        self.free_by_addr.insert(start, len);
        self.free_by_size.insert((len, start));
    }

    fn take_free(&mut self, start: u32, len: u32) {
        self.free_by_addr.remove(&start);
        self.free_by_size.remove(&(len, start));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{rd32, wr32, wr8};

    /// Each test gets its own 16 MB of guest memory, so tests can run in parallel.
    fn heap(n: u32) -> Heap {
        static RESERVE: std::sync::Once = std::sync::Once::new();
        RESERVE.call_once(crate::loader::reserve_memory);
        let start = 0x1000_0000 + n * 0x0100_0000;
        Heap::new(start, start + 0x0100_0000)
    }

    #[test]
    fn freed_blocks_are_reused() {
        let mut h = heap(0);
        let a = h.alloc(0, 100, false).unwrap();
        let b = h.alloc(0, 100, false).unwrap();
        assert_eq!(a % 16, 0);
        assert_eq!(b, a + 128); // 100 -> 112 rounded, + 16 slack
        assert!(h.free(a));
        assert_eq!(h.alloc(0, 50, false), Some(a)); // the hole is reused
        assert_eq!(h.warnings, 0);
    }

    #[test]
    fn neighbours_merge_when_freed() {
        let mut h = heap(1);
        let a = h.alloc(0, 1000, false).unwrap();
        let b = h.alloc(0, 1000, false).unwrap();
        let c = h.alloc(0, 1000, false).unwrap();
        let _guard = h.alloc(0, 16, false).unwrap(); // keeps c's end from touching the big free range
        h.free(a);
        h.free(c);
        h.free(b); // a, b, c become one range again
        assert_eq!(h.alloc(0, 3000, false), Some(a));
    }

    #[test]
    fn best_fit_takes_the_smallest_hole() {
        let mut h = heap(2);
        let big = h.alloc(0, 4000, false).unwrap();
        let _x = h.alloc(0, 16, false).unwrap();
        let small = h.alloc(0, 200, false).unwrap();
        let _y = h.alloc(0, 16, false).unwrap();
        h.free(big);
        h.free(small);
        assert_eq!(h.alloc(0, 150, false), Some(small));
    }

    #[test]
    fn zero_flag_clears_reused_memory() {
        let mut h = heap(3);
        let a = h.alloc(0, 64, false).unwrap();
        wr32(a, 0x1234_5678);
        h.free(a);
        assert_eq!(h.alloc(0, 64, false), Some(a));
        assert_eq!(rd32(a), 0x1234_5678); // kept without the flag, as on Windows
        h.free(a);
        assert_eq!(h.alloc(0, 64, true), Some(a));
        assert_eq!(rd32(a), 0);
    }

    #[test]
    fn realloc_grows_in_place_or_moves() {
        let mut h = heap(4);
        let a = h.alloc(0, 100, false).unwrap();
        wr32(a, 42);
        assert_eq!(h.realloc(a, 500, false, false), Some(a)); // free space follows: in place
        assert_eq!(h.size(a), Some(500));
        let _b = h.alloc(0, 100, false).unwrap();
        assert_eq!(h.realloc(a, 2000, false, true), None); // b is in the way
        let moved = h.realloc(a, 2000, true, false).unwrap();
        assert_ne!(moved, a);
        assert_eq!(rd32(moved), 42); // contents kept
        assert_eq!(rd32(moved + 1996), 0); // the added part zeroed
        assert_eq!(h.size(a), None); // the old block is gone
        assert_eq!(h.realloc(moved, 10, false, false), Some(moved)); // shrinking stays
        assert_eq!(h.warnings, 1); // the HeapSize of the old block
    }

    #[test]
    fn overruns_and_unknown_blocks_are_reported() {
        let mut h = heap(5);
        let a = h.alloc(0, 10, false).unwrap();
        wr8(a + 10, 0); // one byte past the end
        assert!(h.free(a));
        assert_eq!(h.warnings, 1);
        assert!(!h.free(a)); // freed twice
        assert!(!h.free(0x1234_0000));
        assert!(!h.free(0)); // NULL: false, but not a game bug
        assert_eq!(h.warnings, 3);
    }

    #[test]
    fn destroy_frees_only_that_heap() {
        let mut h = heap(6);
        let (one, two) = (h.create(), h.create());
        assert_ne!(one, two);
        let a = h.alloc(one, 100, false).unwrap();
        let b = h.alloc(two, 100, false).unwrap();
        assert!(h.destroy(one));
        assert_eq!(h.in_use(), (1, 100));
        assert_eq!(h.size(b), Some(100));
        assert_eq!(h.alloc(two, 100, false), Some(a));
        assert!(!h.destroy(one));
    }

    #[test]
    fn too_big_fails() {
        let mut h = heap(7);
        assert_eq!(h.alloc(0, 0x0100_0000, false), None); // more than the whole range
        assert_eq!(h.alloc(0, u32::MAX, false), None);
        assert!(h.alloc(0, 0, false).is_some()); // zero bytes is a valid, unique block
    }
}
