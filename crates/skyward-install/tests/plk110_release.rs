//! Opt-in release test. Never point the writer at a real device.
use skyward_install::{PhoneCheck, upgrade};
use skyward_vab::Slot;
use std::{env, fs, path::PathBuf};

#[test]
#[ignore = "requires PLK_ZIP, PLK_PREVIOUS and PLK_STOCK release files"]
fn release_roundtrip() -> anyhow::Result<()> {
    let input = |k| PathBuf::from(env::var_os(k).expect("release input"));
    let img = upgrade::unzip(&input("PLK_ZIP"))?;
    assert_eq!(img.len(), 104857600);
    let phone = PhoneCheck::Named(skyward_config::PLK110_NAMES.map(String::from).to_vec());
    upgrade::check(&img, &phone)?;
    assert!(upgrade::check(&img, &PhoneCheck::Named(vec!["wrong-device".into()])).is_err());
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let a = dir.join("recovery_a");
    let b = dir.join("recovery_b");
    fs::copy(input("PLK_PREVIOUS"), &a)?;
    fs::copy(input("PLK_STOCK"), &b)?;
    let targets = upgrade::slots(dir, Slot::A)?;
    assert_eq!(targets, [Slot::A]);
    upgrade::write(dir, &img, &targets, &mut |_, _| {})?;
    assert_eq!(fs::read(&a)?, img);
    assert_eq!(fs::read(&b)?, fs::read(input("PLK_STOCK"))?);
    fs::copy(input("PLK_PREVIOUS"), &b)?;
    let both = upgrade::slots(dir, Slot::B)?;
    assert_eq!(both, [Slot::A, Slot::B]);
    upgrade::write(dir, &img, &both, &mut |_, _| {})?;
    assert_eq!(fs::read(a)?, img);
    assert_eq!(fs::read(b)?, img);
    Ok(())
}
