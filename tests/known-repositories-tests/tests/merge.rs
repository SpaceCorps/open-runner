use known_repositories::merge;

#[test]
fn each_repository_is_listed_once_as_first_written() {
    let found = merge(["Acme/Shop", "globex/api", "acme/shop", "ACME/SHOP", "acme/app"]);
    assert_eq!(found, ["acme/app", "Acme/Shop", "globex/api"]);
}

#[test]
fn only_owner_and_name_counts() {
    let long = format!("acme/{}", "a".repeat(101));
    let bad = [
        "",
        "shop",
        "a/b/c",
        "/shop",
        "acme/",
        "a/..",
        "./a",
        " acme/shop",
        "acme/shop ",
        "acme/sh\top",
        &long,
    ];
    assert_eq!(merge(bad), Vec::<String>::new());
    assert_eq!(merge(["acme/.github"]), ["acme/.github"]);
}
