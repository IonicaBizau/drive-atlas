use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use xxhash_rust::xxh3::Xxh3;

/// Size of each sampled block for the partial hash.
pub const BLOCK: u64 = 16 * 1024;
/// Files up to this size are hashed completely in the first pass.
pub const SMALL: u64 = 64 * 1024;
/// Files this big are hashed one at a time with multi-threaded BLAKE3 (SSD only).
pub const HUGE: u64 = 64 * 1024 * 1024;

pub fn empty_full() -> Vec<u8> {
    blake3::hash(b"").as_bytes().to_vec()
}

/// Cheap fingerprint: first, middle and last 16 KiB. Small files are hashed
/// entirely and also get their full hash right away.
pub fn partial(path: &Path, size: u64) -> io::Result<(Vec<u8>, Option<Vec<u8>>)> {
    if size <= SMALL {
        let data = std::fs::read(path)?;
        if data.len() as u64 != size {
            return Err(io::Error::new(io::ErrorKind::Other, "file changed since indexing"));
        }
        let full = blake3::hash(&data);
        return Ok((full.as_bytes()[..16].to_vec(), Some(full.as_bytes().to_vec())));
    }
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; BLOCK as usize];
    let mut h = Xxh3::new();
    h.update(&size.to_le_bytes());
    for off in [0, size / 2 - BLOCK / 2, size - BLOCK] {
        f.seek(SeekFrom::Start(off))?;
        f.read_exact(&mut buf)?;
        h.update(&buf);
    }
    Ok((h.digest128().to_le_bytes().to_vec(), None))
}

/// Full BLAKE3 content hash. `parallel` must only be set when not already
/// running inside a parallel loop (nested rayon work can exhaust stacks).
pub fn full(path: &Path, size: u64, parallel: bool) -> io::Result<Vec<u8>> {
    let mut h = blake3::Hasher::new();
    if parallel && size >= HUGE {
        h.update_mmap_rayon(path)?;
    } else {
        let f = File::open(path)?;
        h.update_reader(BufReader::with_capacity(1 << 20, f))?;
    }
    Ok(h.finalize().as_bytes().to_vec())
}
