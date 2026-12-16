//! Reading one directory with the metadata the walker needs.
//!
//! macOS: `getattrlistbulk(2)` returns names, types, sizes, dates and file IDs
//! for a whole batch of entries in one syscall instead of one `lstat` per entry.
//! Everywhere else (and as a fallback): `read_dir` + `metadata`.

use std::io;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntKind {
    File,
    Dir,
    /// Symlinks, sockets, devices… never followed or indexed.
    Other,
}

#[derive(Debug, Clone)]
pub struct Ent {
    pub name: String,
    pub kind: EntKind,
    pub size: u64,
    pub mtime: i64,
    pub ino: u64,
    pub dev: Option<u64>,
}

/// Entries of `dir` plus how many entries could not be read.
pub fn list(dir: &Path) -> io::Result<(Vec<Ent>, u64)> {
    #[cfg(target_os = "macos")]
    if std::env::var_os("ATLAS_NO_BULK").is_none() {
        if let Ok(r) = bulk::list(dir) {
            return Ok(r);
        }
    }
    portable(dir)
}

pub fn portable(dir: &Path) -> io::Result<(Vec<Ent>, u64)> {
    let mut out = Vec::new();
    let mut errors = 0;
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else {
            errors += 1;
            continue;
        };
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else {
            errors += 1;
            continue;
        };
        let kind = if ft.is_symlink() {
            EntKind::Other
        } else if ft.is_dir() {
            EntKind::Dir
        } else if ft.is_file() {
            EntKind::File
        } else {
            EntKind::Other
        };
        if kind == EntKind::Other {
            out.push(Ent { name, kind, size: 0, mtime: 0, ino: 0, dev: None });
            continue;
        }
        match e.metadata() {
            Ok(md) => out.push(Ent {
                name,
                kind,
                size: if kind == EntKind::File { md.len() } else { 0 },
                mtime: crate::walk::mtime_of(&md),
                ino: ino_of(&md),
                dev: dev_of(&md),
            }),
            Err(_) => errors += 1,
        }
    }
    Ok((out, errors))
}

#[cfg(unix)]
fn ino_of(md: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.ino()
}
#[cfg(not(unix))]
fn ino_of(_md: &std::fs::Metadata) -> u64 {
    0
}
#[cfg(unix)]
fn dev_of(md: &std::fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.dev())
}
#[cfg(not(unix))]
fn dev_of(_md: &std::fs::Metadata) -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
mod bulk {
    use super::{Ent, EntKind};
    use std::ffi::CString;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    const ATTR_CMN_ERROR: u32 = 0x2000_0000;
    const VREG: u32 = 1;
    const VDIR: u32 = 2;

    struct Fd(libc::c_int);
    impl Drop for Fd {
        fn drop(&mut self) {
            unsafe { libc::close(self.0) };
        }
    }

    fn rd<T: Copy>(buf: &[u8], off: &mut usize) -> io::Result<T> {
        let n = std::mem::size_of::<T>();
        if *off + n > buf.len() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "short attribute buffer"));
        }
        let v = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(*off) as *const T) };
        *off += n;
        Ok(v)
    }

    pub fn list(dir: &Path) -> io::Result<(Vec<Ent>, u64)> {
        let c = CString::new(dir.as_os_str().as_bytes())?;
        let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = Fd(fd);
        let mut al: libc::attrlist = unsafe { std::mem::zeroed() };
        al.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        al.commonattr = libc::ATTR_CMN_RETURNED_ATTRS
            | ATTR_CMN_ERROR
            | libc::ATTR_CMN_NAME
            | libc::ATTR_CMN_DEVID
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_MODTIME
            | libc::ATTR_CMN_FILEID;
        al.fileattr = libc::ATTR_FILE_DATALENGTH;

        let mut buf = vec![0u8; 256 * 1024];
        let mut out = Vec::new();
        let mut errors = 0u64;
        loop {
            let n = unsafe {
                libc::getattrlistbulk(
                    fd.0,
                    &mut al as *mut _ as *mut libc::c_void,
                    buf.as_mut_ptr() as *mut libc::c_void,
                    buf.len(),
                    0,
                )
            };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if n == 0 {
                break;
            }
            let mut base = 0usize;
            for _ in 0..n {
                let mut off = base;
                let len: u32 = rd(&buf, &mut off)?;
                let entry_end = base + len as usize;
                if len == 0 || entry_end > buf.len() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "bad entry length"));
                }
                let ret: libc::attribute_set_t = rd(&buf, &mut off)?;
                let mut err = 0u32;
                if ret.commonattr & ATTR_CMN_ERROR != 0 {
                    err = rd(&buf, &mut off)?;
                }
                let mut name = String::new();
                if ret.commonattr & libc::ATTR_CMN_NAME != 0 {
                    let at = off;
                    let r: libc::attrreference_t = rd(&buf, &mut off)?;
                    let start = at + r.attr_dataoffset as usize;
                    let end = start + (r.attr_length as usize).saturating_sub(1); // drop NUL
                    if end <= entry_end && start <= end {
                        name = String::from_utf8_lossy(&buf[start..end]).into_owned();
                    }
                }
                let mut dev = None;
                if ret.commonattr & libc::ATTR_CMN_DEVID != 0 {
                    let d: libc::dev_t = rd(&buf, &mut off)?;
                    dev = Some(d as u32 as u64);
                }
                let mut objtype = 0u32;
                if ret.commonattr & libc::ATTR_CMN_OBJTYPE != 0 {
                    objtype = rd(&buf, &mut off)?;
                }
                let mut mtime = 0i64;
                if ret.commonattr & libc::ATTR_CMN_MODTIME != 0 {
                    let ts: libc::timespec = rd(&buf, &mut off)?;
                    mtime = ts.tv_sec;
                }
                let mut ino = 0u64;
                if ret.commonattr & libc::ATTR_CMN_FILEID != 0 {
                    ino = rd(&buf, &mut off)?;
                }
                let mut size = 0u64;
                if ret.fileattr & libc::ATTR_FILE_DATALENGTH != 0 {
                    let s: libc::off_t = rd(&buf, &mut off)?;
                    size = s.max(0) as u64;
                }
                base = entry_end;
                if err != 0 || name.is_empty() {
                    errors += 1;
                    continue;
                }
                let kind = match objtype {
                    VREG => EntKind::File,
                    VDIR => EntKind::Dir,
                    _ => EntKind::Other,
                };
                out.push(Ent { name, kind, size: if kind == EntKind::File { size } else { 0 }, mtime, ino, dev });
            }
        }
        Ok((out, errors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fast path must agree with the portable one, entry for entry.
    #[test]
    fn bulk_matches_portable() {
        let dir = std::env::temp_dir().join(format!("atlas-listdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for i in 0..500 {
            std::fs::write(dir.join(format!("file-{i}-ünïcode name.txt")), vec![b'x'; i * 37]).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("sub"), dir.join("link")).unwrap();
        let mut a = list(&dir).unwrap().0;
        let mut b = portable(&dir).unwrap().0;
        a.sort_by(|x, y| x.name.cmp(&y.name));
        b.sort_by(|x, y| x.name.cmp(&y.name));
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!((&x.name, x.kind), (&y.name, y.kind));
            if x.kind != EntKind::Other {
                assert_eq!((x.size, x.mtime, x.ino, x.dev), (y.size, y.mtime, y.ino, y.dev));
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
