//! The Miles Sound System's values (MSS32.DLL): a sample's status.

/// A sample's status (AIL_sample_status, AIL_quick_status): the game takes 3 as "still
/// playing".
pub const QSTAT_DONE: u32 = 1;
pub const QSTAT_LOADED: u32 = 2;
pub const QSTAT_PLAYING: u32 = 3;
