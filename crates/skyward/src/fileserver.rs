//! Session-only FTP. Never start on boot or expose all of internal storage.
use anyhow::{Result, ensure};
use std::{fs, io::Read, net::Ipv4Addr, path::Path};

#[derive(Default)]
pub struct Server {
    live: Option<(skyward_net::ftp::Server, Ipv4Addr, String)>,
}

impl Server {
    pub fn toggle(&mut self) -> Result<()> {
        if self.live.take().is_some() {
            return Ok(());
        }
        let ip = skyward_net::iface::address("wlan0")?;
        ensure!(!ip.is_unspecified() && !ip.is_loopback(), "WLAN is not connected");
        let root = Path::new(skyward_crypto::data::SDCARD);
        ensure!(skyward_block::mount::is_mount_point(root)?, "unlock internal storage first");
        let mut dir = root.to_path_buf();
        for name in ["Skyward", "Transfer"] {
            dir.push(name);
            if let Err(e) = fs::create_dir(&dir)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(e.into());
            }
            ensure!(fs::symlink_metadata(&dir)?.is_dir(), "expected a storage directory");
        }
        let mut nonce = [0u8; 8];
        fs::File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let pass = format!("{:016x}", u64::from_le_bytes(nonce));
        let ftp = skyward_net::ftp::Server::start(dir, ip, 2121, pass.clone())?;
        self.live = Some((ftp, ip, pass));
        Ok(())
    }

    pub fn address(&self) -> Option<String> {
        let (ftp, ip, pass) = self.live.as_ref()?;
        Some(format!("ftp://{ip}:{} · skyward / {pass}", ftp.port()))
    }
}
