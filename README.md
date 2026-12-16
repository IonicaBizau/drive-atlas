<p align="center">
  <img src="app/assets/icon.png" width="112" alt="DriveAtlas icon">
</p>

<h1 align="center">DriveAtlas</h1>

<p align="center">
  <b>Index every drive you own. Search them even when they're unplugged.<br>
  Find duplicate files <i>and whole duplicate folders</i>, and free up space safely.</b>
</p>

<p align="center">
  Rust engine · Tauri desktop app · macOS, Windows & Linux · CLI included
</p>

![Overview](docs/screenshots/dashboard.png)

## Why

You have a laptop, two backup disks, an old external drive and a USB stick. Which one holds the
2019 trip photos? Is that 300 GB "Backup" folder already on another disk? DriveAtlas builds a
catalog of all of them once, keeps it up to date in seconds, and answers those questions instantly —
without the drives being connected.

## Features

- **Fast indexing** — a metadata-only parallel walk (no file contents are read). Each drive gets its
  own worker pool, so several drives are scanned at the same time without thrashing a spinning disk.
- **Offline catalog** — every file and folder goes into a local SQLite index with folder sizes rolled
  up. Disconnected drives stay searchable and browsable; results tell you which disk to plug in.
- **Instant search** — trigram full-text index over all names (substring search like `IMG_12`,
  `vacation 2019`, `.psd`), with filters for drive, connected/offline, type, size and duplicates.
- **Duplicate files** — size → sampled fingerprint → full BLAKE3 hash funnel. Most files are never
  read; hashes are cached, so re-checks only read new or changed files.
- **Duplicate folders** — Merkle-style folder hashes find whole copied trees (even renamed copies)
  and report only the *topmost* duplicate folder instead of thousands of file matches.
- **Packages handled as files** — Logic projects (`.logicx`), Photos/Lightroom libraries, Final Cut
  and iMovie libraries, apps, `.rtfd`, `.sparsebundle` and more are indexed as one item of their type,
  compared as a whole, and their contents are never listed or removed one by one (that would corrupt
  them). You can still look inside when browsing. The extension list is editable.
- **Similar folders** — near-copies (an outdated backup next to the original) with the share in
  common and the files unique to each side, so you can merge before deleting.
- **Space analysis** — treemap per drive, breakdown by file type, largest files/folders, old & large
  files, installers and archives — each one click from cleaning up.
- **Backups vs. waste** — filter duplicates to copies on the *same* drive (real waste) or *across*
  drives (usually backups), and "keep one per drive" selects only the extra copies within a drive.
- **Safe clean-up** — smart selection (keep newest / oldest / shortest path / the copy on a given
  drive / one per drive), moves to the Trash (never permanently deletes), refuses to remove the last copy, and
  re-verifies each item against the index right before touching it.
- **Configurable exclusions** — `node_modules`, `.git`, `target` (next to `Cargo.toml`), virtualenvs,
  caches and OS metadata folders are skipped by default; toggle them or add your own globs.
- **Stays up to date** — when a drive you've indexed is plugged in, DriveAtlas notices and refreshes
  what you indexed on it (only changes are written; switchable in Settings).
- **CSV export** of duplicate sets and search results (also `atlas dupes --csv`, `atlas search … --csv`).
- **Light & dark** themes, keyboard shortcuts (`⌘K` search, `⌘1`–`⌘6` screens, `⌘,` settings).

| Duplicates | Search (with an offline drive) |
| --- | --- |
| ![Duplicates](docs/screenshots/duplicates.png) | ![Search](docs/screenshots/search.png) |

| Space | Browse |
| --- | --- |
| ![Space](docs/screenshots/space.png) | ![Browse](docs/screenshots/browse.png) |

| Similar folders | Packages (Logic projects) in search |
| --- | --- |
| ![Similar](docs/screenshots/similar.png) | ![Packages](docs/screenshots/search-packages.png) |

| Drives | Settings |
| --- | --- |
| ![Drives](docs/screenshots/drives.png) | ![Settings](docs/screenshots/settings.png) |

<p align="center"><img src="docs/screenshots/dashboard-dark.png" width="80%" alt="Dark mode"></p>

## Performance

Measured on an Apple Silicon MacBook (internal SSD), home folder with **446,000 files / 342 GB**:

| Task | Time |
| --- | --- |
| First index | **19 s** (walk ≈ 8 s, writing the index ≈ 11 s) |
| Re-index, nothing changed | **5 s** (only ≈ 0.3 s of index writes) |
| First duplicate check (282k candidate files, 40 GB read and BLAKE3-verified) | 76 s |
| Duplicate re-check (cached hashes) | **2.5 s** |
| Search across the whole index | ~1 ms in SQLite, ~30 ms end-to-end in the CLI |

How it stays fast:

- **Walk**: a work-stealing pool per drive. On macOS each directory is read with `getattrlistbulk(2)` —
  names, types, sizes, dates and file IDs for a whole batch of entries in one syscall (≈ 1.6× faster
  than `readdir` + `lstat` per entry: 413k files listed in ~2.8 s warm). Elsewhere `read_dir` +
  metadata. Excluded folders are pruned before they're entered; never crosses into other mounted volumes.
- **Index writes are diffs**: a rescan compares the walk with what's stored and only writes changed
  rows, so unchanged drives cost almost nothing and cached hashes survive.
- **Duplicate funnel**: only files whose size collides are considered; a 48 KB sample (start, middle,
  end — or the whole file when ≤ 64 KB) separates most of them; only the remaining collisions are fully
  hashed. Files under the reporting threshold (default 4 KB) are only read when they sit inside a folder
  that *might* be duplicated (same structure signature), so folder matching stays exact.
- **Folder hashes**: a structure signature (names + sizes, computed during the walk, zero I/O) rules out
  almost every folder before any content hash is needed.
- **Big files** are read strictly sequentially in 8 MB chunks while the previous chunk is hashed on all
  cores (≈ 1.1 GB/s here, 2× faster than multi-threaded mmap, which causes scattered page faults).
- 16 reader threads per SSD (measured sweet spot; 64 is 2× slower due to kernel contention), 2 per HDD.

## Download

Grab the installer for your OS from the [latest release](https://github.com/IonicaBizau/drive-atlas/releases/latest)
(macOS Apple Silicon & Intel `.dmg`, Windows `.msi`/`.exe`, Linux `.deb`/`.AppImage`).
The macOS build isn't notarized yet — right-click the app and choose **Open** the first time.

## Build from source

Requirements: [Rust](https://rustup.rs) (stable), Node.js 18+, and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS
(on Linux: `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).

```sh
git clone https://github.com/IonicaBizau/drive-atlas
cd drive-atlas/app
npm install
npx tauri build        # → target/release/bundle/ (.app/.dmg, .msi/.exe, .deb/.AppImage)
# or, during development:
npx tauri dev
```

### Command line

The same engine ships as the `atlas` CLI:

```sh
cargo build --release -p atlas-cli
./target/release/atlas index /Volumes/Backup ~/Pictures   # index (drives scan in parallel)
./target/release/atlas dupes --limit 20                   # find duplicate folders & files
./target/release/atlas search vacation 2019 --offline     # search drives that aren't connected
./target/release/atlas stats                              # space overview
./target/release/atlas volumes --mounted                  # list drives and their stable IDs
```

The CLI and the app share the same index (`~/Library/Application Support/DriveAtlas/index.db` on
macOS, `%APPDATA%\DriveAtlas` on Windows, `~/.local/share/DriveAtlas` on Linux). Override it with
`--db` / `ATLAS_DB`.

## How drives are recognised

Paths are stored relative to each volume's root, and each volume is identified by its file-system
UUID (macOS `diskutil`, Linux `/dev/disk/by-uuid`, Windows volume serial), falling back to
label + capacity. So a drive is recognised again even if it mounts at a different path or drive
letter, and everything indexed on it is "online" again the moment it's plugged in.

## Project layout

```
crates/core      atlas-core: walk, index (SQLite + FTS5), search, stats, duplicates, safe actions
crates/cli       atlas command-line tool
app/             Tauri v2 desktop app (Svelte 5 UI in app/src, Rust commands in app/src-tauri)
scripts/         demo-data generator and screenshot script
```

Run the engine tests with `cargo test -p atlas-core --release`.

### Demo data & screenshots

```sh
python3 scripts/make_demo.py /tmp/atlas-demo          # ~100 GB of sparse demo "drives", ~60 MB on disk
for d in "Photo Archive" "Backup HDD" "Work SSD"; do
  ./target/release/atlas --db /tmp/atlas-demo/index.db index "/tmp/atlas-demo/drives/$d" --as-volume "$d"
done
./target/release/atlas --db /tmp/atlas-demo/index.db dupes
scripts/screenshots.sh /tmp/atlas-demo/index.db docs/screenshots   # macOS
```

## Privacy

Everything stays on your machine. DriveAtlas makes no network requests; the index is a local SQLite file.

## License

MIT
