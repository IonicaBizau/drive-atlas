//! DriveAtlas core: index files across drives, search them (even offline),
//! analyze space usage and find duplicate files and folders.

pub mod actions;
pub mod dupes;
pub mod exclude;
pub mod export;
pub mod index;
pub mod listdir;
pub mod progress;
pub mod scan;
pub mod search;
pub mod settings;
pub mod stats;
pub mod util;
pub mod volumes;
pub mod walk;

pub use index::Db;
pub use progress::Progress;
pub use settings::Settings;
