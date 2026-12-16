use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Join a volume mount point with a `/`-separated path relative to it.
pub fn abs_path(mount: &Path, rel: &str) -> PathBuf {
    let mut p = mount.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

/// `dir_rel` + `name` as a `/`-separated relative path.
pub fn join_rel(dir_rel: &str, name: &str) -> String {
    if dir_rel.is_empty() {
        name.to_string()
    } else {
        format!("{dir_rel}/{name}")
    }
}

/// Prefix used to match everything below `rel` (`""` matches all).
pub fn subtree_prefix(rel: &str) -> String {
    if rel.is_empty() {
        String::new()
    } else {
        format!("{rel}/")
    }
}

/// Lower-case extension, or "" when none / unreasonably long.
pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(0) | None => String::new(),
        Some(i) => {
            let e = &name[i + 1..];
            if e.is_empty() || e.len() > 10 {
                String::new()
            } else {
                e.to_ascii_lowercase()
            }
        }
    }
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub const CATEGORIES: &[&str] = &[
    "Videos", "Photos", "Audio", "Archives", "Apps & installers", "Documents", "Code", "Other",
];

pub fn category_of(ext: &str) -> &'static str {
    match ext {
        "mp4" | "mov" | "mkv" | "avi" | "wmv" | "m4v" | "webm" | "flv" | "mpg" | "mpeg" | "mts"
        | "m2ts" | "3gp" | "vob" | "braw" | "r3d" | "fcpbundle" | "imovielibrary" | "tvlibrary" | "theater"
        | "fcpxmld" => "Videos",
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "tif" | "tiff" | "bmp" | "webp" | "raw"
        | "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" | "psd" | "svg" | "avif"
        | "photoslibrary" | "photolibrary" | "migratedphotolibrary" | "aplibrary" | "lrlibrary" | "lrdata"
        | "lrcat" => {
            "Photos"
        }
        "mp3" | "m4a" | "aac" | "flac" | "wav" | "aiff" | "aif" | "ogg" | "opus" | "wma" | "alac"
        | "mid" | "logicx" | "logic" | "band" | "musiclibrary" | "aupreset" => "Audio",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz4" => "Archives",
        "dmg" | "iso" | "pkg" | "exe" | "msi" | "img" | "vmdk" | "vdi" | "vhd" | "vhdx" | "qcow2"
        | "appimage" | "deb" | "rpm" | "ipsw" | "sparseimage" | "sparsebundle" | "app" | "mpkg" | "xip" => {
            "Apps & installers"
        }
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf" | "odt"
        | "ods" | "odp" | "pages" | "numbers" | "key" | "epub" | "csv" | "mobi" | "rtfd" | "scriv" | "graffle"
        | "dtbase2" => "Documents",
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "rb" | "go" | "java" | "kt" | "swift" | "c"
        | "h" | "cpp" | "hpp" | "cs" | "php" | "html" | "css" | "scss" | "json" | "yml" | "yaml"
        | "toml" | "xml" | "sh" | "sql" | "vue" | "svelte" | "lock" | "map" | "xcodeproj" | "xcworkspace"
        | "playground" | "framework" | "bundle" | "plugin" | "kext" | "appex" | "xpc" | "vst" | "vst3"
        | "component" | "aaxplugin" => "Code",
        _ => "Other",
    }
}

/// Extensions belonging to a category (for SQL filters).
pub fn exts_of_category(cat: &str) -> Vec<&'static str> {
    const ALL: &[&str] = &[
        "mp4", "mov", "mkv", "avi", "wmv", "m4v", "webm", "flv", "mpg", "mpeg", "mts", "m2ts", "3gp",
        "vob", "braw", "r3d", "jpg", "jpeg", "png", "gif", "heic", "heif", "tif", "tiff", "bmp",
        "webp", "raw", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "psd", "svg", "avif",
        "mp3", "m4a", "aac", "flac", "wav", "aiff", "aif", "ogg", "opus", "wma", "alac", "mid",
        "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "lz4", "dmg", "iso", "pkg",
        "exe", "msi", "img", "vmdk", "vdi", "vhd", "vhdx", "qcow2", "appimage", "deb", "rpm",
        "ipsw", "sparseimage", "sparsebundle", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
        "txt", "md", "rtf", "odt", "ods", "odp", "pages", "numbers", "key", "epub", "csv", "mobi",
        "rs", "js", "ts", "tsx", "jsx", "py", "rb", "go", "java", "kt", "swift", "c", "h", "cpp",
        "hpp", "cs", "php", "html", "css", "scss", "json", "yml", "yaml", "toml", "xml", "sh",
        "sql", "vue", "svelte", "lock", "map", "fcpbundle", "imovielibrary", "tvlibrary", "theater",
        "fcpxmld", "photoslibrary", "photolibrary", "migratedphotolibrary", "aplibrary", "lrlibrary",
        "lrdata", "lrcat", "logicx", "logic", "band", "musiclibrary", "aupreset", "app", "mpkg", "xip",
        "rtfd", "scriv", "graffle", "dtbase2", "xcodeproj", "xcworkspace", "playground", "framework",
        "bundle", "plugin", "kext", "appex", "xpc", "vst", "vst3", "component", "aaxplugin",
    ];
    ALL.iter().copied().filter(|e| category_of(e) == cat).collect()
}

/// SQL fragment `ext IN (...)` / `ext NOT IN (...)` for a category.
pub fn category_sql(cat: &str, column: &str) -> String {
    if cat == "Other" {
        let known: Vec<String> = CATEGORIES
            .iter()
            .filter(|c| **c != "Other")
            .flat_map(|c| exts_of_category(c))
            .map(|e| format!("'{e}'"))
            .collect();
        format!("{column} NOT IN ({})", known.join(","))
    } else {
        let list: Vec<String> = exts_of_category(cat).iter().map(|e| format!("'{e}'")).collect();
        if list.is_empty() {
            "0".into()
        } else {
            format!("{column} IN ({})", list.join(","))
        }
    }
}
