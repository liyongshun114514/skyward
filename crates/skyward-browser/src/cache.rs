//! Validate the unpacked AERA v1.5.6 tree before reusing executable code.
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;
use std::{
    fs,
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

// Sorted archive members: path, NUL, F/L, SHA256(contents or relative link).
const TREE: &str = "6d1ce79122a67977b71cfe24c572b2d68abd90e8cdcb8435bdd64c0c1def576d";

fn collect(base: &Path, dir: &Path, names: &mut Vec<String>) -> Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    ensure!(meta.is_dir() && meta.mode() & 0o022 == 0, "unsafe cache directory");
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.strip_prefix(base)?.to_str().ok_or_else(|| anyhow::anyhow!("invalid name"))?;
        ensure!(name.len() <= 240, "long cache path");
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            collect(base, &path, names)?;
            continue;
        }
        // These empty mount targets and the embedded hook are recreated by the launcher.
        if matches!(
            name,
            "dev/null"
                | "dev/urandom"
                | "dev/zero"
                | "dev/kgsl-3d0"
                | "dev/ion"
                | "dev/dma_heap/system"
                | "etc/resolv.conf"
                | "usr/share/fonts/skyward/MiSansVF.ttf"
                | "usr/lib/libskyward_wpe_hook.so"
        ) {
            ensure!(meta.is_file() && meta.nlink() == 1, "invalid mount target");
            continue;
        }
        ensure!(
            meta.is_symlink() || (meta.is_file() && meta.nlink() == 1 && meta.mode() & 0o6022 == 0),
            "invalid member"
        );
        names.push(name.to_owned());
        ensure!(names.len() <= 445, "extra members");
    }
    Ok(())
}

pub(crate) fn valid(root: &Path, stop: &AtomicBool) -> Result<bool> {
    let mut names = Vec::new();
    collect(root, root, &mut names)?;
    if names.len() != 445 {
        return Ok(false);
    }
    names.sort_unstable();
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    for name in names {
        let p = root.join(&name);
        hash.update(name.as_bytes());
        if p.is_symlink() {
            hash.update(b"\0L");
            hash.update(Sha256::digest(fs::read_link(p)?.as_os_str().as_encoded_bytes()));
        } else {
            hash.update(b"\0F");
            let mut file = fs::File::open(p)?;
            let mut part = Sha256::new();
            loop {
                ensure!(!stop.load(Ordering::Relaxed), "cancelled");
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                part.update(&buf[..n]);
            }
            hash.update(part.finalize());
        }
    }
    Ok(hex::encode(hash.finalize()) == TREE)
}
