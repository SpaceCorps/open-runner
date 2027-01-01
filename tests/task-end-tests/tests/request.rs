use serde_json::{Value, json};
use task_end::{Outcome, Process, Reply, Request, answer, reply};

fn read(v: Value) -> Option<Request> {
    serde_json::from_value(v).ok()
}

#[test]
fn only_numbers_and_the_two_actions_pass() {
    let good = read(json!({ "action": "kill", "processes": [{ "pid": 12, "start": "18446744073709551615" }] }));
    assert_eq!(good.unwrap().args(), ["kill", "12:18446744073709551615"]);
    let one = |pid: Value, start: Value| json!({ "action": "end", "processes": [{ "pid": pid, "start": start }] });
    for bad in [
        one(json!(0), json!("1")),
        one(json!(-1), json!("1")),
        one(json!("1; reboot"), json!("1")),
        one(json!(2), json!("")),
        one(json!(2), json!("+1")),
        one(json!(2), json!("1 2")),
        one(json!(2), json!("$(id)")),
        one(json!(2), json!(5)),
        json!({ "action": "stop", "processes": [{ "pid": 2, "start": "1" }] }),
        json!({ "action": "end", "processes": [] }),
        json!({ "action": "end", "processes": vec![json!({ "pid": 2, "start": "1" }); task_end::MOST + 1] }),
        json!({ "action": "end", "processes": [{ "pid": 2, "start": "1" }], "tree": true }),
    ] {
        assert!(read(bad.clone()).is_none(), "{bad}");
    }
}

#[test]
fn what_the_machine_says_counts_over_rtm() {
    let request = read(json!({ "action": "end", "processes": [
        { "pid": 5, "start": "50" }, { "pid": 1, "start": "1" }, { "pid": 6, "start": "60" }, { "pid": 7, "start": "70" }
    ] }))
    .unwrap();
    let output = concat!(
        "name 5 cargo\nname 1 systemd\n",
        "own 1 1 protected This process is never ended from here\n",
        r#"rtm {"results":[{"pid":5,"start":"50","outcome":"denied","message":"no"},{"pid":6,"start":"60","outcome":"done"}]}"#,
        "\nown 5 50 done \n",
    );
    let Reply::Ended(ended) = reply(&request, output) else {
        panic!("not ended");
    };
    let outcomes: Vec<_> = ended.iter().map(|e| (e.process.pid, e.outcome)).collect();
    assert_eq!(
        outcomes,
        [
            (5, Outcome::Done),
            (1, Outcome::Protected),
            (6, Outcome::Done),
            (7, Outcome::Failed)
        ]
    );
    assert_eq!(ended[0].process, Process { pid: 5, start: 50 });
    assert_eq!(ended[0].name, "cargo");
    assert_eq!(
        answer(&ended)["results"][0],
        json!({ "pid": 5, "start": "50", "outcome": "done" })
    );
    assert_eq!(reply(&request, "outdated mm\n"), Reply::Outdated("mm".into()));
    assert_eq!(reply(&request, "missing mm\n"), Reply::Missing("mm".into()));
}
