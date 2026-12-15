//! Write files straight into CircuitPython's CIRCUITPY filesystem (FAT, stored
//! in the board's flash). Useful when the OS can't show the USB drive - e.g.
//! inside WSL the drive attaches to WSL's kernel, not to Windows Explorer.
//! The board is reset afterwards, exactly like copying files and replugging.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

/// Location of the FAT volume inside the flash image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FatRegion {
    pub offset: usize,
    pub len: usize,
}

/// Find a FAT boot sector on a 4 KiB boundary.
#[must_use]
pub fn find(flash: &[u8]) -> Option<FatRegion> {
    let mut off = 0;
    while off + 512 <= flash.len() {
        let b = &flash[off..off + 512];
        let sig = b[510] == 0x55 && b[511] == 0xAA;
        let jump = b[0] == 0xEB || b[0] == 0xE9;
        let bps = u16::from_le_bytes([b[11], b[12]]);
        let fat_name = &b[54..57] == b"FAT" || &b[82..85] == b"FAT";
        if sig && jump && bps == 512 && fat_name {
            let small = u16::from_le_bytes([b[19], b[20]]) as usize;
            let large = u32::from_le_bytes([b[32], b[33], b[34], b[35]]) as usize;
            let sectors = if small != 0 { small } else { large };
            let len = sectors * 512;
            if len >= 64 * 1024 && off + len <= flash.len() {
                return Some(FatRegion { offset: off, len });
            }
        }
        off += 4096;
    }
    None
}

/// Files to write: path relative to the drive root (with `/`), contents.
pub type FileSet = Vec<(String, Vec<u8>)>;

/// Collect files from what the user picked: a folder's *contents* go to the
/// drive root (so a project folder with code.py + lib/ maps 1:1), single
/// files go to the root by name.
pub fn collect(paths: &[PathBuf]) -> Result<FileSet> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, p, &mut out)?;
        } else {
            let name = p.file_name().ok_or_else(|| anyhow!("bad path {}", p.display()))?;
            out.push((name.to_string_lossy().to_string(), std::fs::read(p).with_context(|| p.display().to_string())?));
        }
    }
    Ok(out)
}

fn walk(base: &Path, dir: &Path, out: &mut FileSet) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "__pycache__" {
            continue;
        }
        let path = e.path();
        if path.is_dir() {
            walk(base, &path, out)?;
        } else {
            let rel = path.strip_prefix(base).unwrap_or(&path);
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/");
            out.push((rel, std::fs::read(&path)?));
        }
    }
    Ok(())
}

/// Write `files` into the CIRCUITPY volume inside `flash`.
pub fn write_files(flash: &mut [u8], files: &FileSet) -> Result<FatRegion> {
    let region = find(flash).ok_or_else(|| {
        anyhow!("No CIRCUITPY drive in flash. Is CircuitPython installed and has it booted once?")
    })?;
    let mut img = Cursor::new(flash[region.offset..region.offset + region.len].to_vec());
    {
        let fs = fatfs::FileSystem::new(&mut img, fatfs::FsOptions::new()).context("CIRCUITPY is not a valid FAT volume")?;
        {
        let root = fs.root_dir();
        for (path, data) in files {
            let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            let Some((file, dirs)) = parts.split_last() else { continue };
            let mut d = root.clone();
            for name in dirs {
                d = match d.open_dir(name) {
                    Ok(x) => x,
                    Err(_) => d.create_dir(name).with_context(|| format!("mkdir {name}"))?,
                };
            }
            let mut f = d.create_file(file).with_context(|| format!("create {path}"))?;
            f.truncate()?;
            f.write_all(data).with_context(|| format!("write {path} (is CIRCUITPY full?)"))?;
            f.flush()?;
        }
        }
        fs.unmount()?;
    }
    let img = img.into_inner();
    if img.len() != region.len {
        bail!("filesystem image changed size");
    }
    flash[region.offset..region.offset + region.len].copy_from_slice(&img);
    Ok(region)
}

/// List files on the drive (for diagnostics/tests).
pub fn list(flash: &[u8]) -> Result<Vec<String>> {
    let region = find(flash).ok_or_else(|| anyhow!("no CIRCUITPY drive"))?;
    let mut img = Cursor::new(flash[region.offset..region.offset + region.len].to_vec());
    let fs = fatfs::FileSystem::new(&mut img, fatfs::FsOptions::new())?;
    let mut out = Vec::new();
    fn rec<T: fatfs::ReadWriteSeek>(d: fatfs::Dir<'_, T>, prefix: &str, out: &mut Vec<String>) {
        for e in d.iter().filter_map(Result::ok) {
            let n = e.file_name();
            if n == "." || n == ".." {
                continue;
            }
            let p = format!("{prefix}{n}");
            if e.is_dir() {
                rec(e.to_dir(), &format!("{p}/"), out);
            } else {
                out.push(p);
            }
        }
    }
    rec(fs.root_dir(), "", &mut out);
    Ok(out)
}
