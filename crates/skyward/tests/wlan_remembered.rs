//! Import the build 22 record with its original writer as a fixture.
#[path = "../src/remembered.rs"]
mod remembered;

#[test]
fn a_record_that_cannot_be_read_is_not_mistaken_for_an_empty_record() {
    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join("wlan");
    std::fs::write(&record, [0xff]).unwrap();
    assert!(remembered::import(&record).is_err());
    assert_eq!(std::fs::read(&record).unwrap(), [0xff]);
}

#[test]
fn the_legacy_file_is_read_only_and_duplicates_do_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join(std::path::Path::new(remembered::FILE).file_name().unwrap());
    let text = "4142\tpsk\told password\n4142\tpsk\tnew password\n";
    std::fs::write(&record, text).unwrap();
    let networks = remembered::import(&record).unwrap();
    assert_eq!(networks.all().len(), 1);
    assert_eq!(networks.get(b"AB").unwrap().password.0, "new password");
    assert_eq!(std::fs::read_to_string(&record).unwrap(), text);
}
