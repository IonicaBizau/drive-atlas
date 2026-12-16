use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Progress {
    /// Listing directories (metadata only).
    Walk {
        files: u64,
        dirs: u64,
        bytes: u64,
        errors: u64,
        /// Files found under the same roots last time (0 when unknown).
        expected_files: u64,
        current: String,
        elapsed_ms: u64,
    },
    /// Writing a walked tree into the index.
    Writing { volume: String, files: u64 },
    /// Hashing duplicate candidates.
    Hash {
        phase: String,
        files_done: u64,
        files_total: u64,
        bytes_done: u64,
        bytes_total: u64,
        elapsed_ms: u64,
    },
    /// Computing folder hashes.
    Folders,
}
