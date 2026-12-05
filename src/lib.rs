//! A git merge driver for Org mode files: merges entry by entry, so that edits of
//! different entries never conflict and an entry closed on two devices merges
//! whatever each wrote around it. What still cannot be merged is kept twice, the
//! other side's copy tagged `:SYNC_CONFLICT:`; the result never has conflict markers.

pub mod diff;
pub mod merge;
pub mod org;

pub use merge::{Merged, Stats, merge, merge_with};
