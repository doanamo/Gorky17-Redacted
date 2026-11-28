//! KERNEL32's values (winbase.h, winnt.h): the invalid handle, file access, creation and
//! attributes, page protection, virtual memory and heap flags, string mapping, FILETIME's epoch.

pub const INVALID_HANDLE_VALUE: u32 = 0xffff_ffff;

/// CreateFileA's access (the one we check) and creation modes.
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const CREATE_NEW: u32 = 1;
pub const CREATE_ALWAYS: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
pub const OPEN_ALWAYS: u32 = 4;
pub const TRUNCATE_EXISTING: u32 = 5;

/// File attributes (FindFirstFileA, GetFileAttributesA).
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
pub const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;

/// Page protection (CreateFileMappingA).
pub const PAGE_READONLY: u32 = 2;

/// Windows' page size (x86): memory is committed and decommitted in pages.
pub const PAGE_SIZE: u32 = 0x1000;
/// Windows' allocation granularity: reserved regions start and end at multiples of it.
pub const ALLOCATION_GRANULARITY: u32 = 0x1_0000;

/// VirtualAlloc's and VirtualFree's operations.
pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_DECOMMIT: u32 = 0x4000;
pub const MEM_RELEASE: u32 = 0x8000;

/// HeapAlloc's and HeapReAlloc's flags.
pub const HEAP_ZERO_MEMORY: u32 = 8;
pub const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x10;

/// LCMapStringA's mappings.
pub const LCMAP_LOWERCASE: u32 = 0x100;
pub const LCMAP_UPPERCASE: u32 = 0x200;

/// FILETIME (100 ns steps since 1601) of the Unix epoch, 1970-01-01.
pub const FILETIME_1970: u64 = 116_444_736_000_000_000;
