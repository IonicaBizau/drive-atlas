//! Compare directory-listing strategies: `cargo run --release --example walkbench -- <dir> [rounds]`
use atlas_core::exclude::Excluder;
use atlas_core::walk::{self, WalkStats};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = std::path::PathBuf::from(args.get(1).expect("dir"));
    let rounds: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3);
    let excl = Excluder::new(&atlas_core::settings::default_excludes()).unwrap();
    let pkgs = walk::packages(&atlas_core::settings::default_packages());
    for r in 0..rounds * 2 {
        let portable = r % 2 == 1;
        if portable {
            std::env::set_var("ATLAS_NO_BULK", "1");
        } else {
            std::env::remove_var("ATLAS_NO_BULK");
        }
        let stats = WalkStats::default();
        let t = Instant::now();
        let tree = walk::walk(&root, &excl, &pkgs, &stats, &AtomicBool::new(false), true, 16).unwrap();
        println!(
            "{:<9} {:>7.2}s  {} files",
            if portable { "portable" } else { "bulk" },
            t.elapsed().as_secs_f64(),
            tree.file_count
        );
    }
}
