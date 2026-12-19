//! Where what the pages keep between starts lives: the settings, and the
//! WLAN networks joined with their passwords, each in a file of the
//! recovery's own on /metadata, which every phone here has, which needs no
//! screen lock to open, and which is there before the data partition opens,
//! in fastboot too. Skyward keeps /metadata read-only; it is writable only
//! while a file is written.

use anyhow::{Context, Result};
use skyward_block::mount;
use skyward_net::saved::SavedNetworks;
use skyward_ui::settings::{Kept, Settings};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Settings and saved WLAN records share the same mount; keep their
/// writable windows from ending under one another.
static METADATA_ACCESS: Mutex<()> = Mutex::new(());

const METADATA: &str = "/metadata";
const FOLDER: &str = "/metadata/skyward";
const FILE: &str = "/metadata/skyward/settings.json";
/// The networks joined. Their passwords are in it, so it is root's alone
/// to read and to write.
const NETWORKS: &str = "/metadata/skyward/networks.json";
#[path = "remembered.rs"]
mod remembered;
#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;

pub fn legacy_networks() -> Result<SavedNetworks> {
    with_metadata(|| remembered::import(Path::new(remembered::FILE)))
}

const NETWORKS_MODE: u32 = 0o600;

/// What the settings file holds. The recovery starts as well where it
/// cannot be read, as with /metadata damaged, so why goes to the kernel
/// log.
pub fn read() -> Result<Kept> {
    Ok(kept(FILE, with_metadata(|| read_record(FILE, Settings::read))))
}

fn kept<T>(file: &str, result: Result<Kept<T>>) -> Kept<T> {
    result.unwrap_or_else(|e| {
        // A parser error may quote part of a network record. Log only the context.
        let _ = skyward_sys::kmsg(&format!("{file} unreadable; leaving it alone: {e}"));
        Kept::Unreadable
    })
}

// Only a missing file on a mounted filesystem permits initialising a new
// record. A failed read or parse leaves the Keeper disabled for this boot.
fn read_record<T>(file: &str, parse: impl FnOnce(&str) -> Result<T>) -> Result<Kept<T>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Kept::Held(Box::new(parse(&text).with_context(|| format!("parse {file}"))?))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Kept::Nothing),
        Err(e) => Err(e).with_context(|| format!("read {file}")),
    }
}

/// What the file of networks holds, read as the settings are.
pub fn read_networks() -> Result<Kept<SavedNetworks>> {
    Ok(kept(NETWORKS, with_metadata(|| read_record(NETWORKS, SavedNetworks::read))))
}

/// Write `settings` whole: into a file beside theirs, flushed, then moved
/// over it, with /metadata writable only meanwhile.
pub fn write(settings: &Settings) -> Result<()> {
    write_whole(FILE, &settings.text(), None)
}

/// Write `networks` whole, as the settings are written, into a file no one
/// but root reads.
pub fn write_networks(networks: &SavedNetworks) -> Result<()> {
    write_whole(NETWORKS, &networks.text(), Some(NETWORKS_MODE))
}

fn write_whole(file: &str, text: &str, mode: Option<u32>) -> Result<()> {
    with_metadata(|| {
        skyward_vab::metadata_writable(true)?;
        let wrote = write_file(file, text, mode).and_then(|()| {
            // Do not leave a second copy of a forgotten password behind.
            if file == NETWORKS {
                for old in [remembered::FILE, "/metadata/skyward/wlan.new"] {
                    match fs::remove_file(old) {
                        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e).with_context(|| format!("remove {old}")),
                        _ => {}
                    }
                }
                File::open(FOLDER)?.sync_all()?;
            }
            Ok(())
        });
        let back = skyward_vab::metadata_writable(false);
        wrote?;
        back
    })
}

/// Write `text` into a file beside `file`, then move it over `file`. With a
/// `mode`, the file is made anew with it, so that what an earlier write
/// left behind lends it no other.
fn write_file(file: &str, text: &str, mode: Option<u32>) -> Result<()> {
    let writing = format!("{file}.new");
    fs::create_dir_all(FOLDER).with_context(|| format!("make {FOLDER}"))?;
    fs::set_permissions(FOLDER, fs::Permissions::from_mode(0o700)).context("keep settings private to root")?;
    let mut made = match mode {
        None => File::create(&writing).with_context(|| format!("make {writing}"))?,
        Some(mode) => {
            match fs::remove_file(&writing) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e).with_context(|| format!("take away {writing}")),
                _ => {}
            }
            OpenOptions::new().write(true).create_new(true).mode(mode).open(&writing).with_context(|| format!("make {writing}"))?
        }
    };
    made.write_all(text.as_bytes()).with_context(|| format!("write {writing}"))?;
    made.sync_all().with_context(|| format!("write {writing}"))?;
    fs::rename(&writing, file).with_context(|| format!("move {writing} over {file}"))?;
    File::open(FOLDER).and_then(|folder| folder.sync_all()).with_context(|| format!("write {FOLDER}"))
}

/// Do `work` on /metadata, mounted read-only for the moment where it is not
/// mounted, as in fastboot, and taken away again after.
fn with_metadata<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let _access = METADATA_ACCESS.lock().unwrap_or_else(|held| held.into_inner());
    let at = Path::new(METADATA);
    let start = Instant::now();
    let owned = acquire_metadata(
        || mount::is_mount_point(at),
        || mount::mount_ro(&Path::new(skyward_block::BY_NAME).join("metadata"), at),
        || start.elapsed(),
        std::thread::sleep,
    )?;
    let done = work();
    if owned {
        mount::umount(at)?;
    }
    done
}

// The by-name link can appear after the recovery starts. Retry only the
// mount, never the work (which could already have written a file).
fn acquire_metadata(
    mut mounted: impl FnMut() -> Result<bool>,
    mut mount_ro: impl FnMut() -> Result<&'static str>,
    elapsed: impl Fn() -> Duration,
    mut sleep: impl FnMut(Duration),
) -> Result<bool> {
    const LIMIT: Duration = Duration::from_secs(5);
    const STEP: Duration = Duration::from_millis(100);
    let mut retries = 0;
    loop {
        let result = if mounted()? { Ok(None) } else { mount_ro().map(Some) };
        match result {
            Ok(fs) => {
                if retries > 0 {
                    crate::bootlog::line(format!("{METADATA} ready ({}) after {retries} retries, {} ms", fs.unwrap_or("already mounted"), elapsed().as_millis()));
                }
                return Ok(fs.is_some());
            }
            Err(e) => {
                let transient = e.downcast_ref::<std::io::Error>().is_some_and(|io| {
                    matches!(io.kind(), ErrorKind::NotFound | ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::ResourceBusy)
                });
                if !transient || elapsed() >= LIMIT {
                    crate::bootlog::line(format!("{METADATA} mount failed after {retries} retries, {} ms: {e:#}", elapsed().as_millis()));
                    return Err(e);
                }
                if retries == 0 {
                    crate::bootlog::line(format!("{METADATA} not ready, retrying for up to 5 s: {e:#}"));
                }
                sleep(STEP.min(LIMIT.saturating_sub(elapsed())));
                retries += 1;
            }
        }
    }
}
