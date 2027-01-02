use ai_settings::{load, remove, save};

#[test]
fn the_key_is_kept_unless_a_new_one_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub/ai.json");
    assert_eq!(load(&path).unwrap().hint(), "");
    save(&path, Some(" sk-ant-test-abcd1234 "), "a").unwrap();
    save(&path, None, "b").unwrap();
    save(&path, Some(""), "c").unwrap();
    let s = load(&path).unwrap();
    assert_eq!(
        (s.key.as_str(), s.model.as_str(), s.hint()),
        ("sk-ant-test-abcd1234", "c", "1234")
    );
    for bad in ["short", "has space in it", "quote\"inside-key", "line\nbreak-in-key"] {
        assert!(save(&path, Some(bad), "c").is_err(), "{bad}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    remove(&path).unwrap();
    remove(&path).unwrap();
    assert!(load(&path).unwrap().key.is_empty());
}

#[test]
fn a_broken_file_is_not_quoted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ai.json");
    std::fs::write(&path, r#"{"key": 12345678901234}"#).unwrap();
    let error = format!("{:#}", load(&path).err().unwrap());
    assert!(!error.contains("12345"), "{error}");
}
