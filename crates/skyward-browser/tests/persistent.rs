#![cfg(unix)]
use skyward_browser::runtime::{PrepareStage, prepare_runtime};
use std::{fs, sync::atomic::AtomicBool, time::Instant};

#[test]
#[ignore = "requires pinned AERA runtime.xz via AERA_XZ"]
fn reopens_without_archive_and_rebuilds_damaged_worker() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let store = root.path().join("runtime-v1");
    let xz = root.path().join("runtime.xz");
    let input = std::env::var_os("AERA_XZ").unwrap();
    fs::copy(&input, &xz)?;
    let run = |unpack: bool| -> anyhow::Result<_> {
        let mut expanded = false;
        let now = Instant::now();
        let dir = prepare_runtime(
            Some(&xz),
            &store,
            Default::default(),
            &AtomicBool::new(false),
            &mut |stage| match stage {
                PrepareStage::Downloading { .. } => panic!("unexpected download"),
                PrepareStage::Unpacking { .. } => expanded = true,
                PrepareStage::CheckingCache => (),
            },
        )?;
        eprintln!("unpacked={expanded}, elapsed={:?}", now.elapsed());
        assert_eq!(expanded, unpack);
        Ok(dir)
    };
    let dir = run(true)?;
    fs::remove_file(&xz)?;
    fs::write(dir.join("usr/lib/libskyward_wpe_hook.so"), b"stub")?;
    fs::create_dir_all(dir.join("usr/share/fonts/skyward"))?;
    fs::write(dir.join("usr/share/fonts/skyward/MiSansVF.ttf"), [])?;
    run(false)?;
    let worker = dir.join("usr/bin/aera-browser-worker");
    let original = fs::read(&worker)?;
    fs::write(&worker, vec![0; original.len()])?;
    fs::copy(input, &xz)?;
    run(true)?;
    assert_eq!(fs::read(worker)?, original);
    run(false)?;
    Ok(())
}
