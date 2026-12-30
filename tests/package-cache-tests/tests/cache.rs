use package_cache::{IMAGE, check_url, config, prepare};

#[test]
fn only_a_plain_address_is_taken() {
    assert_eq!(check_url(" http://10.0.0.2:7879/ ").unwrap(), "http://10.0.0.2:7879");
    assert_eq!(check_url("https://cache.lan").unwrap(), "https://cache.lan");
    for bad in [
        "",
        "10.0.0.2:7879",
        "ftp://a",
        "http://",
        "http://a b",
        "http://a/path",
        "http://a:0",
        "http://a:x",
        "http://user@a",
        "http://a';id;'",
        "http://a|b",
        "http://-a",
        "http://a\nb",
    ] {
        assert!(check_url(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_configuration_is_read_only_and_capped() {
    let text = config(51200);
    assert!(text.contains("max_size=51200m") && !text.contains("@MAX_MB@"));
    assert!(text.contains("if ($request_method !~ ^(GET|HEAD)$) { return 405; }"));
    assert!(text.contains("proxy_pass_request_headers off;"));
    assert!(text.contains("proxy_ssl_verify on;"));
}

#[test]
fn start_writes_the_configuration_and_publishes_one_port() {
    let dir = tempfile::tempdir().unwrap();
    let args = prepare(dir.path(), 100, "127.0.0.1:7879".parse().unwrap()).unwrap();
    assert!(args.contains(&"--publish=127.0.0.1:7879:8080".to_string()));
    assert_eq!(args.last().unwrap(), IMAGE);
    let written = std::fs::read_to_string(dir.path().join("config/default.conf.template")).unwrap();
    assert_eq!(written, config(100));
    assert!(dir.path().join("data").is_dir());
}
