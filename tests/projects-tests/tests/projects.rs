use projects::{Project, check, folder_key, load, project_of, save};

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
