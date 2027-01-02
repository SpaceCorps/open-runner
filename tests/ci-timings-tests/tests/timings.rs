use ci_timings::{Kind, LogAnalyzer, Run, aggregate, parse_jobs, steps};

#[test]
fn history_is_summed_by_job_the_most_time_first() {
    let run = |job, ended, seconds, failed| Run {
        repository: "o/a",
        job,
        ended,
        seconds,
        failed,
    };
    let jobs = aggregate(
        [
            run("CI / web", 200, 50, false),
            run("CI / cargo", 300, 900, true),
            run("CI / cargo", 250, 100, false),
            run("CI / cargo", 10, 5000, false),
        ],
        100,
    );
    assert_eq!(jobs.len(), 2);
    let cargo = &jobs[0];
    assert_eq!(cargo.job, "CI / cargo");
    assert_eq!(
        (cargo.runs, cargo.failed, cargo.total_s, cargo.avg_s, cargo.max_s),
        (2, 1, 1000, 500, 900)
    );
    assert_eq!(cargo.recent.iter().map(|r| r.ended).collect::<Vec<_>>(), [250, 300]);
    let many = aggregate((0..100).map(|i| run("j", i, 1, false)), 0);
    assert_eq!((many[0].runs, many[0].recent.len()), (100, ci_timings::RECENT));
}

#[test]
fn steps_are_measured_over_runs_without_skipped_ones() {
    let jobs = parse_jobs(
        r#"{"jobs":[
        {"id":1,"name":"cargo","status":"completed","conclusion":"success","steps":[
          {"name":"test","conclusion":"success","started_at":"2027-01-01T00:00:00Z","completed_at":"2027-01-01T00:05:00Z"},
          {"name":"lint","conclusion":"success","started_at":"2027-01-01T00:05:00Z","completed_at":"2027-01-01T00:06:00Z"},
          {"name":"deploy","conclusion":"skipped","started_at":null,"completed_at":null}]},
        {"id":2,"name":"cargo","status":"completed","conclusion":"success","steps":[
          {"name":"test","conclusion":"success","started_at":"2027-01-01T00:00:00+01:00","completed_at":"2027-01-01T00:03:00+01:00"}]}]}"#,
    )
    .unwrap();
    let steps = steps(&jobs);
    assert_eq!(steps.len(), 2);
    assert_eq!(
        (steps[0].name.as_str(), steps[0].avg_s, steps[0].max_s),
        ("test", 240, 300)
    );
    assert!((steps[0].share - 480.0 / 540.0).abs() < 1e-9);
    assert!(parse_jobs("<html>").is_err());
}

fn analyse(lines: &str) -> ci_timings::LogReport {
    let mut log = LogAnalyzer::default();
    lines.lines().for_each(|l| log.push(l));
    log.finish()
}

#[test]
fn a_cargo_log_names_its_slow_programs_tests_builds_and_gaps() {
    let report = analyse(
        "\u{feff}2027-01-01T00:00:00.0000000Z ##[group]Run cargo test --workspace
2027-01-01T00:10:00.0000000Z \u{1b}[1m\u{1b}[32m    Finished\u{1b}[0m `test` profile [unoptimized + debuginfo] target(s) in 10m 00s
2027-01-01T00:10:00.1000000Z      Running unittests src/lib.rs (target/debug/deps/app-0123456789abcdef)
2027-01-01T00:10:00.2000000Z running 2 tests
2027-01-01T00:11:00.2000000Z test slow::one has been running for over 60 seconds
2027-01-01T00:16:30.2000000Z test slow::one ... ok
2027-01-01T00:16:30.3000000Z test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 390.10s
2027-01-01T00:16:30.4000000Z      Running tests/cli.rs (target/debug/deps/cli-fedcba9876543210)
2027-01-01T00:16:31.0000000Z test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.50s
2027-01-01T00:16:32.0000000Z    Doc-tests app
2027-01-01T00:16:40.0000000Z test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.00s
a line with no time",
    );
    let of = |kind| {
        report
            .hotspots
            .iter()
            .filter(|h| h.kind == kind)
            .map(|h| (h.name.as_str(), h.seconds))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        of(Kind::TestProgram),
        [("app (unittests src/lib.rs)", 390), ("app (doc-tests)", 7)]
    );
    // 60 s before the warning, and 330 s after it.
    assert_eq!(of(Kind::SlowTest), [("slow::one", 390)]);
    assert_eq!(of(Kind::Build), [("cargo build, test profile", 600)]);
    assert_eq!(
        of(Kind::QuietGap),
        [
            ("no output for 10m 00s", 600),
            ("no output for 5m 30s", 330),
            ("no output for 1m 00s", 60)
        ]
    );
    assert!(report.hotspots.windows(2).all(|w| w[0].seconds >= w[1].seconds));
    let build = report.hotspots.iter().find(|h| h.kind == Kind::Build).unwrap();
    assert!(build.detail.contains("cargo test --workspace"), "{}", build.detail);
    assert_eq!(
        report.summary,
        "3 test programs ran one after another, 6m 37s together; 1 of them took over 5 minutes each, 6m 30s together."
    );
    assert!(report.excerpts.iter().all(|l| !l.contains('\u{1b}')));
}

fn slow_tests(report: &ci_timings::LogReport) -> Vec<(&str, u64, &str)> {
    report
        .hotspots
        .iter()
        .filter(|h| h.kind == Kind::SlowTest)
        .map(|h| (h.name.as_str(), h.seconds, h.detail.as_str()))
        .collect()
}

#[test]
fn a_slow_test_of_terse_output_ends_with_its_program() {
    let report = analyse(
        "2027-01-01T00:00:00Z      Running tests/a.rs (target/debug/deps/a-00ff)
2027-01-01T00:01:00Z test waits has been running for over 60 seconds
2027-01-01T00:01:10Z test result: ok. 1 passed; 0 failed; finished in 70.00s
2027-01-01T00:01:11Z      Running tests/b.rs (target/debug/deps/b-00ff)
2027-01-01T00:02:11Z test hangs has been running for over 60 seconds
2027-01-01T03:00:00Z ##[error]The operation was canceled.",
    );
    assert_eq!(
        slow_tests(&report),
        [
            ("hangs", 3 * 3600 - 71, "in b (tests/b.rs), never finished"),
            ("waits", 70, "in a (tests/a.rs), finished, at most this long"),
        ]
    );
}

#[test]
fn a_slow_test_that_should_panic_is_known_by_its_name() {
    let report = analyse(
        "2027-01-01T00:01:00Z test boom has been running for over 60 seconds
2027-01-01T00:01:30Z test boom - should panic ... ok
2027-01-01T01:00:00Z done",
    );
    assert_eq!(slow_tests(&report), [("boom", 90, "ran over 60 s, ok")]);
}

#[test]
fn a_huge_log_gives_bounded_output() {
    let mut log = LogAnalyzer::default();
    for i in 0..3000 {
        log.push(&format!("     Running tests/t{i}.rs (target/debug/deps/t{i}-00ff)"));
        log.push(&format!("test result: ok. 1 passed; finished in {}.00s", i % 900));
        log.push(&format!("test x{i} has been running for over 60 seconds"));
        log.push(&format!("error: {}", "y".repeat(10_000)));
        log.push("    Finished `test` profile [unoptimized] target(s) in 1h 2m 3s");
    }
    let report = log.finish();
    assert!(report.hotspots.len() <= 55);
    assert!(report.excerpts.len() <= 120);
    assert!(report.excerpts.iter().all(|l| l.chars().count() <= 400));
    assert!(report.summary.starts_with("3000 test programs"));
    assert_eq!(report.hotspots[0].seconds, 3723);
}
