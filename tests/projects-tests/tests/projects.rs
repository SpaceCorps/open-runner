use projects::{Project, check, folder_key, load, project_of, replace, save};

fn project(name: &str, organizations: &[&str], repositories: &[&str], folders: &[&str]) -> Project {
    let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
    Project {
        name: name.into(),
        organizations: owned(organizations),
        repositories: owned(repositories),
        folders: owned(folders),
    }
}

#[test]
fn the_most_specific_rule_wins() {
    let all = [
        project("Org", &["acme"], &[], &[]),
        project("Repo", &[], &["acme/shop"], &[]),
        project("Folder", &[], &[], &["D:\\git\\acme"]),
        project("Deeper", &[], &[], &["d:/git/acme/shop/web/"]),
    ];
    let of = |owner, repository, folder| project_of(&all, owner, repository, folder);
    assert_eq!(of("Acme", "Acme/other", ""), Some("Org"));
    assert_eq!(of("acme", "acme/Shop", ""), Some("Repo"));
    assert_eq!(of("acme", "acme/shop", "D:/Git/Acme/shop"), Some("Folder"));
    assert_eq!(of("acme", "acme/shop", "D:\\git\\acme\\shop\\web"), Some("Deeper"));
    assert_eq!(of("other", "other/x", "D:\\git\\acme"), Some("Folder"));
    // A folder rule ends between two parts of a path.
    assert_eq!(of("other", "other/x", "D:\\git\\acme-two"), None);
    // Without an owner the repository is only a project's name.
    assert_eq!(of("", "acme/shop", ""), None);
}

#[test]
fn case_counts_outside_windows() {
    let all = [project("P", &[], &[], &["/home/Ann/work"])];
    assert_eq!(project_of(&all, "", "x", "/home/Ann/work/a"), Some("P"));
    assert_eq!(project_of(&all, "", "x", "/home/ann/work"), None);
    assert_eq!(folder_key("\\\\Server\\Share\\"), "//server/share");
}

#[test]
fn what_is_not_right_is_refused() {
    let one = |p| check(&[p]).is_err();
    assert!(one(project("", &[], &[], &[])));
    assert!(one(project(" x", &[], &[], &[])));
    assert!(one(project("x\ny", &[], &[], &[])));
    assert!(one(project("x", &["a/b"], &[], &[])));
    assert!(one(project("x", &[], &["acme"], &[])));
    assert!(one(project("x", &[], &["acme/.."], &[])));
    assert!(one(project("x", &[], &[], &["/"])));
    let two = |a, b| check(&[a, b]).is_err();
    assert!(two(project("A", &[], &[], &[]), project("a", &[], &[], &[])));
    assert!(two(
        project("A", &["acme"], &[], &[]),
        project("B", &["ACME"], &[], &[])
    ));
    assert!(two(
        project("A", &[], &[], &["C:\\x"]),
        project("B", &[], &[], &["c:/x/"])
    ));
    assert!(check(&[project("A", &["acme"], &["acme/a"], &["/x"])]).is_ok());
}

#[test]
fn they_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new/projects.toml");
    assert_eq!(load(&path).unwrap(), []);
    let mine = [
        project("A \"b\"", &["acme"], &[], &["C:\\x y"]),
        project("B", &[], &["o/r"], &[]),
    ];
    save(&path, &mine).unwrap();
    assert_eq!(load(&path).unwrap(), mine);
    assert!(save(&path, &[project("", &[], &[], &[])]).is_err());
    save(&path, &[]).unwrap();
    assert_eq!(load(&path).unwrap(), []);
}

#[test]
fn names_are_counted_in_characters() {
    let one = |name: &str| check(&[project(name, &[], &[], &[])]);
    assert!(one(&"\u{44f}".repeat(80)).is_ok());
    assert!(one(&"\u{44f}".repeat(81)).is_err());
    assert!(check(&[project("A", &[], &[], &[&format!("/{}", "\u{44f}".repeat(900))])]).is_ok());
}

#[test]
fn the_names_of_other_lines_are_taken() {
    for name in ["Total", "other", "No project"] {
        assert!(check(&[project(name, &[], &[], &[])]).is_err(), "{name}");
    }
}

#[test]
fn owners_of_any_server() {
    let all = [project("P", &["~ann", "\u{c4}cme"], &["~bob/a b"], &[])];
    check(&all).unwrap();
    assert_eq!(project_of(&all, "~ann", "~ann/x", ""), Some("P"));
    assert_eq!(project_of(&all, "\u{e4}cme", "\u{e4}cme/x", ""), Some("P"));
}

#[test]
fn a_change_to_old_projects_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("projects.toml");
    let a = [project("A", &["acme"], &[], &[])];
    let b = [project("B", &[], &[], &[])];
    replace(&path, &[], &a).unwrap();
    assert!(replace(&path, &[], &b).is_err());
    assert_eq!(load(&path).unwrap(), a);
    replace(&path, &a, &b).unwrap();
    assert_eq!(load(&path).unwrap(), b);
}

#[test]
fn many_save_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("projects.toml");
    let one = [project("A", &["acme"], &[], &[])];
    save(&path, &one).unwrap();
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..50 {
                    save(&path, &one).unwrap();
                    assert_eq!(load(&path).unwrap(), one);
                }
            });
        }
    });
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
