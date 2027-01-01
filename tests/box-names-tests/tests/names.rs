use box_names::{build_folder, folder_project, is_per_folder, project_name};

#[test]
fn a_known_repository_names_the_project_whatever_the_folder() {
    for folder in ["app", "app-wt-fix", "piece-3"] {
        assert_eq!(folder_project("Some-Owner/App", folder), "some-owner--app");
    }
    assert_eq!(folder_project("", "My App"), "my-app");
}

#[test]
fn repositories_do_not_share_a_name() {
    let names = [
        "a-b/c", "a/b-c", "a/b--c", "a--b/c", "o/x.y", "o/x-y", "o/x_y", "o/.x", "o/x", "p/x",
    ]
    .map(|r| folder_project(r, "f"));
    for (i, name) in names.iter().enumerate() {
        assert!(!names[..i].contains(name), "{name}");
        // The box takes it as a folder's name.
        assert_eq!(&project_name(name), name);
    }
}

#[test]
fn what_is_made_from_a_folder_is_per_folder() {
    for path in [
        "/work/target",
        "/work/web/node_modules",
        "/work/dist",
        "/work/.next",
        "/work/target-linux",
        "/cargo/target",
        "/cargo-target",
        "/var/cargo_target",
        "/var/app.target",
    ] {
        assert!(is_per_folder(path), "{path}");
    }
    for path in [
        "/usr/local/cargo/registry",
        "/usr/local/rustup",
        "/usr/lib/node_modules",
        "/var/targets",
        "/var/mytarget",
    ] {
        assert!(!is_per_folder(path), "{path}");
    }
    assert_ne!(build_folder("PC", "/a"), build_folder("PC", "/b"));
    assert_ne!(build_folder("PC", "/a"), build_folder("Mac", "/a"));
}
