use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExcludeRule {
    /// Folder name glob (`node_modules`, `*.photoslibrary`) or, when it
    /// contains a `/`, an absolute path glob (`/proc`).
    pub pattern: String,
    pub group: String,
    pub enabled: bool,
    /// Only exclude when a sibling with this name exists (e.g. `target` next to `Cargo.toml`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_sibling: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub excludes: Vec<ExcludeRule>,
    /// Smallest file size checked/shown as a duplicate file (bytes). Smaller files
    /// are still compared when they sit inside possibly-duplicated folders.
    pub min_dupe_size: u64,
    pub include_hidden: bool,
    pub ssd_threads: usize,
    pub hdd_threads: usize,
    /// Run duplicate detection right after indexing.
    pub find_dupes_after_scan: bool,
    /// Re-hash files before moving them to the trash.
    pub verify_before_trash: bool,
    /// Folder extensions treated as single files ("packages"): Logic projects,
    /// photo libraries, app bundles… Their contents are indexed but never
    /// reported or removed individually.
    pub packages: Vec<String>,
    /// Re-index a known drive automatically when it is connected (app only).
    pub auto_rescan: bool,
}

pub fn default_packages() -> Vec<String> {
    [
        // audio projects
        "logicx", "logic", "band", "aupreset",
        // photo & video libraries
        "photoslibrary", "photolibrary", "migratedphotolibrary", "aplibrary", "lrlibrary", "lrdata",
        "fcpbundle", "imovielibrary", "tvlibrary", "musiclibrary", "theater", "fcpxmld",
        // apps & plug-ins
        "app", "framework", "bundle", "plugin", "kext", "appex", "xpc", "prefpane", "saver",
        "qlgenerator", "mdimporter", "component", "vst", "vst3", "aaxplugin", "mpkg",
        // documents
        "rtfd", "pages", "numbers", "key", "scriv", "graffle", "dtbase2", "xcodeproj",
        "xcworkspace", "playground",
        // disk images
        "sparsebundle",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn rule(pattern: &str, group: &str, enabled: bool) -> ExcludeRule {
    ExcludeRule { pattern: pattern.into(), group: group.into(), enabled, when_sibling: None }
}

pub fn default_excludes() -> Vec<ExcludeRule> {
    let mut v = Vec::new();
    for p in [
        "node_modules", ".git", ".svn", ".hg", ".venv", "venv", "__pycache__", ".gradle", "Pods",
        "DerivedData", ".next", ".nuxt", ".cache", ".tox", ".mypy_cache", ".pytest_cache",
        ".terraform", "bower_components",
    ] {
        v.push(rule(p, "Development", true));
    }
    v.push(ExcludeRule {
        pattern: "target".into(),
        group: "Development".into(),
        enabled: true,
        when_sibling: Some("Cargo.toml".into()),
    });
    v.push(rule("build", "Development", false));
    v.push(rule("dist", "Development", false));
    for p in [
        ".Spotlight-V100", ".fseventsd", ".Trashes", ".DocumentRevisions-V100", ".TemporaryItems",
        "System Volume Information", "$RECYCLE.BIN", "/proc", "/sys", "/dev", "/run",
        "/System/Volumes/Data/private/var/vm", "/System/Volumes/Data/.Spotlight-V100",
    ] {
        v.push(rule(p, "System", true));
    }
    for p in ["Caches", ".Trash", "*.photoslibrary", "*.app"] {
        v.push(rule(p, "Optional", false));
    }
    v
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            excludes: default_excludes(),
            min_dupe_size: 4096,
            include_hidden: true,
            ssd_threads: 16,
            hdd_threads: 2,
            find_dupes_after_scan: true,
            verify_before_trash: true,
            packages: default_packages(),
            auto_rescan: true,
        }
    }
}

impl Settings {
    pub fn default_path() -> PathBuf {
        crate::index::data_dir().join("settings.json")
    }

    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}
