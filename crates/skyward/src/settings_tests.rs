use super::*;
use skyward_ui::settings::Keeper;
use std::cell::Cell;
use std::io::Error;

fn absent() -> Result<&'static str> {
    Err(Error::from_raw_os_error(2)).context("mount metadata as ext4")
}

#[test]
fn early_enoent_then_f2fs() {
    let time = Cell::new(Duration::ZERO);
    let owned = acquire_metadata(
        || Ok(false),
        || if time.get().as_millis() < 635 { absent() } else { Ok("f2fs") },
        || time.get(),
        |wait| time.set(time.get() + wait),
    ).unwrap();
    assert!(owned);
    assert_eq!(time.get(), Duration::from_millis(700));
}

#[test]
fn no_sleep_on_success_or_permanent_failure() {
    let now = || Duration::ZERO;
    let never = |_| panic!("unexpected delay");
    assert!(acquire_metadata(|| Ok(false), || Ok("f2fs"), now, never).unwrap());
    assert!(!acquire_metadata(|| Ok(true), || panic!("already mounted"), now, never).unwrap());
    let denied = || Err(Error::from(ErrorKind::PermissionDenied)).context("mount metadata");
    assert!(acquire_metadata(|| Ok(false), denied, now, never).is_err());
    assert!(acquire_metadata(|| Ok(false), || anyhow::bail!("unsupported filesystem"), now, never).is_err());
}

#[test]
fn mount_appearing_during_retry_is_not_ours() {
    let time = Cell::new(Duration::ZERO);
    let owned = acquire_metadata(|| Ok(!time.get().is_zero()), absent, || time.get(), |wait| time.set(time.get() + wait)).unwrap();
    assert!(!owned);
    assert_eq!(time.get(), Duration::from_millis(100));
}

#[test]
fn persistent_enoent_stops_at_five_seconds_and_disables_writes() {
    let time = Cell::new(Duration::ZERO);
    let result = acquire_metadata(|| Ok(false), absent, || time.get(), |wait| time.set(time.get() + wait));
    assert_eq!(time.get(), Duration::from_secs(5));
    let record = kept::<Settings>(FILE, result.map(|_| Kept::Nothing));
    assert_eq!(record, Kept::Unreadable);
    let mut keeper = Keeper::new(&record);
    assert!(keeper.due(Settings::default(), 0).is_none());
    assert!(keeper.due(Settings::default(), 60_000).is_none());
}

#[test]
fn only_missing_records_allow_initialisation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("record.json");
    let file = path.to_str().unwrap();
    assert_eq!(kept(file, read_record(file, Settings::read)), Kept::Nothing);
    assert_eq!(kept(file, read_record(file, SavedNetworks::read)), Kept::Nothing);
    for broken in [b"{".as_slice(), &[0xff]] {
        fs::write(file, broken).unwrap();
        assert_eq!(kept(file, read_record(file, Settings::read)), Kept::Unreadable);
        let networks = kept(file, read_record(file, SavedNetworks::read));
        assert_eq!(networks, Kept::Unreadable);
        let mut keeper = Keeper::new(&networks);
        assert!(keeper.due(SavedNetworks::default(), 0).is_none());
        assert!(keeper.due(SavedNetworks::default(), 60_000).is_none());
        assert_eq!(fs::read(file).unwrap(), broken);
    }
    fs::write(file, Settings::default().text()).unwrap();
    assert_eq!(kept(file, read_record(file, Settings::read)), Kept::Held(Box::default()));
    fs::write(file, SavedNetworks::default().text()).unwrap();
    assert_eq!(kept(file, read_record(file, SavedNetworks::read)), Kept::Held(Box::default()));
}
