#!/usr/bin/env python3
"""Creates a synthetic set of "drives" for demos, screenshots and manual testing.

Big files are sparse (they take almost no real disk space) but have distinct
content in the blocks DriveAtlas samples, so duplicates behave realistically.
Photos are tiny procedurally drawn PNGs (padded to camera-like sizes) so
thumbnails render.

    python3 scripts/make_demo.py /tmp/atlas-demo
    atlas --db /tmp/atlas-demo/index.db index /tmp/atlas-demo/drives/* ...
"""
import os, random, struct, subprocess, sys, zlib, shutil

root = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "atlas-demo")
drives = os.path.join(root, "drives")
rng = random.Random(42)
MB, GB = 1_000_000, 1_000_000_000


def png(w, h, seed):
    r = random.Random(seed)
    c1 = [r.randrange(40, 230) for _ in range(3)]
    c2 = [r.randrange(40, 230) for _ in range(3)]
    sun = (r.randrange(w // 5, 4 * w // 5), r.randrange(h // 6, h // 2), r.randrange(10, h // 4))
    horizon = r.randrange(h // 2, 4 * h // 5)
    land = [r.randrange(20, 120) for _ in range(3)]
    rows = []
    for y in range(h):
        row = bytearray([0])
        t = y / h
        for x in range(w):
            if y > horizon + 6 * __import__("math").sin(x / 17 + seed):
                k = (y - horizon) / (h - horizon + 1)
                px = [int(land[i] * (1 - 0.5 * k)) for i in range(3)]
            else:
                px = [int(c1[i] + (c2[i] - c1[i]) * t) for i in range(3)]
                if (x - sun[0]) ** 2 + (y - sun[1]) ** 2 < sun[2] ** 2:
                    px = [255, 236, 170]
            row += bytes(px)
        rows.append(bytes(row))

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(b"".join(rows), 6))
        + chunk(b"IEND", b"")
    )


def sparse(path, size, seed, head=b""):
    """A file of `size` bytes, mostly holes, with unique data where it matters."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    r = random.Random(seed)
    with open(path, "wb") as f:
        f.truncate(size)
        blk = lambda: bytes(r.getrandbits(8) for _ in range(min(16384, size)))
        f.seek(0)
        f.write(head or blk())
        if size > 65536:
            f.seek(size // 2 - 8192)
            f.write(blk())
            f.seek(size - 16384)
            f.write(blk())
            f.seek(size // 3)
            f.write(blk())


PNG_CACHE = {}


def photo(path, seed, size=None):
    if seed not in PNG_CACHE:
        PNG_CACHE[seed] = png(144, 96, seed)
    sparse(path, size or random.Random(seed).randrange(3 * MB, 9 * MB), seed + 1000, PNG_CACHE[seed])


def small(path, seed, size=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    r = random.Random(seed)
    with open(path, "wb") as f:
        f.write(bytes(r.getrandbits(8) for _ in range(size or r.randrange(5000, 60000))))


def copy_tree(src, dst):
    """Copy keeping files sparse: APFS clones (cp -c) where available."""
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if subprocess.call(["cp", "-cRp", src, dst], stderr=subprocess.DEVNULL) != 0:
        subprocess.check_call(["cp", "-Rp", "--sparse=always", src, dst])


def h(*a):
    return zlib.crc32(repr(a).encode()) & 0xFFFF


if os.path.exists(root):
    shutil.rmtree(root)

# ── Photo Archive (will be "unplugged") ─────────────────────────────────────
pa = os.path.join(drives, "Photo Archive")
trips = ["Italy Vacation", "Iceland Roadtrip", "Kyoto Spring", "Lisbon Weekend", "Alps Hiking"]
seed = 1
for year, trip in zip([2019, 2019, 2020, 2021, 2022], trips):
    for i in range(18):
        photo(f"{pa}/Photos/{year}/{trip}/IMG_{1000 + seed:04d}.JPG", seed)
        seed += 1
for i in range(6):
    sparse(f"{pa}/Videos/Wedding 2021/CLIP_{i:03d}.MOV", rng.randrange(1 * GB, 3 * GB), 500 + i)
sparse(f"{pa}/Lightroom/Catalog.lrcat", 900 * MB, 600)
for i in range(30):
    small(f"{pa}/Documents/Scans/scan_{i:03d}.pdf", 700 + i, rng.randrange(200_000, 2_000_000))

# ── Backup HDD ──────────────────────────────────────────────────────────────
bk = os.path.join(drives, "Backup HDD")
copy_tree(f"{pa}/Photos/2019", f"{bk}/MacBook Backup 2022/Pictures/2019")  # duplicate folders
copy_tree(f"{pa}/Photos/2020/Kyoto Spring", f"{bk}/Old Photos/Kyoto Spring (copy)")
copy_tree(f"{pa}/Videos/Wedding 2021", f"{bk}/Movies/Wedding")
sparse(f"{bk}/Installers/macOS Sonoma.dmg", 13 * GB, 800)
sparse(f"{bk}/Installers/Xcode_15.xip", 7 * GB, 801)
sparse(f"{bk}/Installers/Windows11.iso", 6 * GB, 802)
sparse(f"{bk}/Installers/Office Installer.pkg", 2 * GB, 803)
for i in range(40):
    small(f"{bk}/MacBook Backup 2022/Documents/Invoices/invoice-2022-{i:03d}.pdf", 900 + i)
for i, n in enumerate(["Album 1", "Album 2", "Live Sessions"]):
    for t in range(12):
        sparse(f"{bk}/Music/{n}/{t + 1:02d} Track.flac", rng.randrange(20 * MB, 45 * MB), 1000 + i * 50 + t)
sparse(f"{bk}/Archives/project-files-2020.zip", 4 * GB, 1100)
sparse(f"{bk}/Archives/old-website.tar.gz", 600 * MB, 1101)
for i in range(25):
    small(f"{bk}/MacBook Backup 2022/Documents/Notes/note-{i}.md", 1200 + i, rng.randrange(2000, 9000))
os.utime(f"{bk}/Archives/project-files-2020.zip", (1500000000, 1500000000))
os.utime(f"{bk}/Installers/Windows11.iso", (1580000000, 1580000000))

# An outdated copy of the Lisbon trip: most photos, plus a couple of edits.
for s_ in range(55, 70):
    photo(f"{bk}/Old Photos/Lisbon (old export)/IMG_{1000 + s_:04d}.JPG", s_)
for k in range(2):
    photo(f"{bk}/Old Photos/Lisbon (old export)/IMG_{1100 + k:04d}-edit.JPG", 300 + k)

# ── Work SSD ────────────────────────────────────────────────────────────────
ws = os.path.join(drives, "Work SSD")
for p in ["Brand Refresh", "Mobile App", "Annual Report"]:
    for i in range(8):
        small(f"{ws}/Projects/{p}/assets/asset_{i:02d}.svg", h(p, i))
    for i in range(10):
        small(f"{ws}/Projects/{p}/src/module_{i}.ts", h(p, i, 1), rng.randrange(3000, 20000))
    for i in range(50):  # excluded by default
        small(f"{ws}/Projects/{p}/node_modules/pkg{i}/index.js", i, 4000)
    sparse(f"{ws}/Exports/{p} Final.mp4", rng.randrange(800 * MB, 2 * GB), h(p))
    sparse(f"{ws}/Exports/{p} Final v2.mp4", rng.randrange(800 * MB, 2 * GB), (h(p)) + 1)
copy_tree(f"{ws}/Exports", f"{bk}/Work Exports Backup")
for s in range(5, 12):  # downloaded twice
    photo(f"{ws}/Downloads/IMG_{1000 + s:04d}.JPG", s)
    photo(f"{ws}/Downloads/IMG_{1000 + s:04d} (1).JPG", s)
sparse(f"{ws}/Downloads/macOS Sonoma.dmg", 13 * GB, 800)
sparse(f"{ws}/Downloads/Zoom.pkg", 120 * MB, 1300)
sparse(f"{ws}/Video Edits/Timeline Render.mov", 9 * GB, 1301)
sparse(f"{ws}/Video Edits/Proxy Media/proxy_001.mov", 2 * GB, 1302)

# Packages: folders that behave like files.
for song in ["Midnight Drive", "Summer Demo"]:
    base = f"{ws}/Music Production/{song}.logicx"
    small(f"{base}/Alternatives/000/ProjectData", h(song, "pd"), 400_000)
    for t in range(6):
        sparse(f"{base}/Resources/Audio Files/Track {t + 1}.wav", 180 * MB + t * MB, h(song, t))
copy_tree(f"{ws}/Music Production/Midnight Drive.logicx", f"{bk}/Music/Logic Backups/Midnight Drive.logicx")
lib = f"{pa}/Libraries/Family.photoslibrary"
for i in range(40):
    sparse(f"{lib}/originals/{i % 16:X}/IMG_{5000 + i}.HEIC", 3 * MB + i * 50_000, 2000 + i)
small(f"{lib}/database/Photos.sqlite", 2100, 900_000)

print(root)
