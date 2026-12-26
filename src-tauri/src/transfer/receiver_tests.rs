use super::*;

#[test]
fn restores_a_declared_mtime_after_finalize() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    std::fs::write(&path, b"x").unwrap();
    let old = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(old))
        .unwrap();
    restore_file_mtime(&path, 1_600_000_000_000).unwrap();
    let after = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(
        after.duration_since(UNIX_EPOCH).unwrap().as_millis(),
        1_600_000_000_000
    );
}
