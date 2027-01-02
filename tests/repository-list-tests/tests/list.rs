use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use repository_list::{Kept, Limits};

const HOUR: Duration = Duration::from_secs(3600);

fn limits() -> Limits {
    Limits {
        fresh: HOUR,
        failed: HOUR,
        per_page: 2,
        most_pages: 3,
        longest: HOUR,
    }
}

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|n| n.to_string()).collect()
}

/// Pages of two, out of `all`.
fn pages(all: &'static [&'static str]) -> impl FnMut(usize) -> Result<Vec<String>, String> {
    move |page| Ok(names(&all[(page - 1) * 2..(page * 2).min(all.len())]))
}

#[test]
fn reads_up_to_the_short_page_and_keeps_the_list() {
    let kept = Kept::new(limits());
    let found = kept.list(pages(&["a/1", "a/2", "a/3"]));
    assert_eq!(found.names, names(&["a/1", "a/2", "a/3"]));
    assert_eq!(found.error, None);
    let again = kept.list(|_| panic!("the list is still good"));
    assert_eq!(again.names, found.names);
}

#[test]
fn stops_at_the_most_pages_or_the_longest_time() {
    let all = &["a/1", "a/2", "a/3", "a/4", "a/5", "a/6", "a/7"];
    let found = Kept::new(limits()).list(pages(all));
    assert_eq!(found.names.len(), 6);
    assert_eq!(found.error.as_deref(), Some("only the first 6 were read"));

    let slow = Limits {
        longest: Duration::ZERO,
        ..limits()
    };
    let found = Kept::new(slow).list(pages(all));
    assert_eq!(found.error.as_deref(), Some("only the first 2 were read"));
}

#[test]
fn a_failed_read_keeps_the_names_of_before() {
    let kept = Kept::new(Limits {
        fresh: Duration::ZERO,
        ..limits()
    });
    kept.list(pages(&["a/1", "a/2", "a/3"]));
    let found = kept.list(|_| Err("refused".into()));
    assert_eq!(found.names, names(&["a/1", "a/2", "a/3"]));
    assert_eq!(found.error.as_deref(), Some("refused"));
}

#[test]
fn no_second_caller_waits_for_a_slow_read() {
    let kept = Kept::new(limits());
    let (asked, is_asked) = mpsc::channel();
    let (answer, answered) = mpsc::channel::<()>();
    thread::scope(|scope| {
        // Moved in, as a receiver is not to be shared.
        let kept = &kept;
        scope.spawn(move || {
            kept.list(|_| {
                asked.send(()).unwrap();
                answered.recv().unwrap();
                Ok(names(&["a/1"]))
            })
        });
        is_asked.recv().unwrap();
        let meanwhile = kept.list(|_| panic!("one caller asks at a time"));
        assert!(meanwhile.error.unwrap().contains("still being read"));
        answer.send(()).unwrap();
    });
}
