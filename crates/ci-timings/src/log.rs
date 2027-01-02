//! A job's log, line by line: cargo's test programs and builds, tests that the test harness calls slow, and the longest
//! times without a line. Only what is found is kept, and only so much of it, however long the log is.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{Hotspot, Kind, duration};

const MOST_PROGRAMS: usize = 20;
const MOST_SLOW: usize = 20;
const MOST_BUILDS: usize = 10;
const MOST_GAPS: usize = 5;
/// Shorter than this is not a gap worth naming.
const GAP: f64 = 60.0;
/// A test program that took longer than this is counted as slow.
const LONG_PROGRAM: f64 = 300.0;
/// libtest says a test is slow after this long.
const WARNED: f64 = 60.0;
const MOST_RUNNING: usize = 1000;
const MOST_EXCERPTS: usize = 120;
const LINE: usize = 240;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LogReport {
    /// The longest first.
    pub hotspots: Vec<Hotspot>,
    /// What the log says as a whole.
    pub summary: String,
    /// Lines that show what ran, for the model to read.
    pub excerpts: Vec<String>,
}

#[derive(Default)]
pub struct LogAnalyzer {
    /// The command of the step, as GitHub groups it.
    command: String,
    /// The test program that last started.
    program: String,
    /// The time and text of the last line that had a time.
    last: Option<(f64, String)>,
    programs: Vec<Hotspot>,
    program_count: u64,
    program_seconds: f64,
    long_count: u64,
    long_seconds: f64,
    /// Tests called slow that have not ended: when they were called so, and in which program.
    running: HashMap<String, (Option<f64>, String)>,
    slow: Vec<Hotspot>,
    builds: Vec<Hotspot>,
    gaps: Vec<Hotspot>,
    excerpts: Vec<String>,
}

/// Without terminal colours and other control characters.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len().min(4 * LINE));
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // ESC [ ... letter
            if chars.next() == Some('[') {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else if c == '\t' || (!c.is_control() && c != '\u{feff}') {
            out.push(c);
            // Nothing looked for is this far into a line.
            if out.len() >= 2000 {
                break;
            }
        }
    }
    out
}

fn cut(text: &str) -> String {
    text.chars().take(LINE).collect()
}

/// The time GitHub puts before each line, and the rest.
fn timed(line: &str) -> (Option<f64>, &str) {
    if let Some((first, rest)) = line.split_once(' ')
        && first.len() >= 20
        && first.as_bytes().get(10) == Some(&b'T')
        && let Ok(t) = first.parse::<jiff::Timestamp>()
    {
        return (Some(t.as_microsecond() as f64 / 1e6), rest);
    }
    (None, line)
}

/// Cargo's "45.12s", "10m 03s" or "1h 2m 3s".
fn took(text: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut any = false;
    for part in text.split_whitespace() {
        let (number, factor) = match part.as_bytes().last()? {
            b's' => (&part[..part.len() - 1], 1.0),
            b'm' => (&part[..part.len() - 1], 60.0),
            b'h' => (&part[..part.len() - 1], 3600.0),
            _ => break,
        };
        let Ok(n) = number.parse::<f64>() else { break };
        if !n.is_finite() || n < 0.0 {
            break;
        }
        total += n * factor;
        any = true;
    }
    any.then_some(total)
}

/// "unittests src/lib.rs (target/debug/deps/app-0123abcd)" as "app (unittests src/lib.rs)".
fn program_of(running: &str) -> Option<String> {
    let (what, path) = running.strip_suffix(')')?.rsplit_once(" (")?;
    if !path.contains("deps") {
        return None;
    }
    let file = path.rsplit(['/', '\\']).next()?.trim_end_matches(".exe");
    let name = match file.rsplit_once('-') {
        Some((name, hash)) if hash.bytes().all(|b| b.is_ascii_hexdigit()) => name,
        _ => file,
    };
    Some(cut(&format!("{name} ({what})")))
}

/// How long a test had run at `to`: what it took to be called slow, and the time since.
fn since_warned(warned: Option<f64>, to: Option<f64>) -> f64 {
    let more = match (warned, to) {
        (Some(from), Some(to)) => (to - from).max(0.0),
        _ => 0.0,
    };
    WARNED + more
}

fn add(list: &mut Vec<Hotspot>, most: usize, one: Hotspot) {
    let at = list.partition_point(|h| h.seconds >= one.seconds);
    if at < most {
        list.insert(at, one);
        list.truncate(most);
    }
}

impl LogAnalyzer {
    pub fn push(&mut self, line: &str) {
        let line = plain(line);
        let (time, text) = timed(&line);
        let trimmed = text.trim();
        if let Some(now) = time {
            if let Some((before, last)) = &self.last
                && now - before >= GAP
            {
                let gap = Hotspot {
                    kind: Kind::QuietGap,
                    name: format!("no output for {}", duration((now - before) as u64)),
                    seconds: (now - before) as u64,
                    detail: format!("after \"{}\", until \"{}\"", cut(last), cut(trimmed)),
                };
                add(&mut self.gaps, MOST_GAPS, gap);
            }
            self.last = Some((now, cut(trimmed)));
        }
        if let Some(command) = trimmed.strip_prefix("##[group]Run ") {
            self.command = cut(command);
            self.program.clear();
            self.excerpt(trimmed);
        } else if let Some(running) = trimmed.strip_prefix("Running ") {
            if let Some(program) = program_of(running) {
                self.program = program;
            }
        } else if let Some(name) = trimmed.strip_prefix("Doc-tests ") {
            self.program = cut(&format!("{name} (doc-tests)"));
        } else if trimmed.starts_with("test result: ") {
            self.result(trimmed, time);
        } else if let Some(test) = trimmed.strip_prefix("test ") {
            self.test(test, time);
        } else if let Some(rest) = trimmed.strip_prefix("Finished ") {
            self.build(rest);
        } else if trimmed.starts_with("##[error]") || trimmed.starts_with("error:") || trimmed.starts_with("error[") {
            self.excerpt(trimmed);
        }
    }

    fn excerpt(&mut self, line: &str) {
        if self.excerpts.len() < MOST_EXCERPTS {
            self.excerpts.push(cut(line));
        }
    }

    fn result(&mut self, line: &str, time: Option<f64>) {
        let Some((counts, seconds)) = line.split_once("finished in ") else {
            return;
        };
        let Some(seconds) = took(seconds) else { return };
        self.ended(line.starts_with("test result: ok"), seconds, time);
        self.program_count += 1;
        self.program_seconds += seconds;
        let name = if self.program.is_empty() {
            "unnamed test program".into()
        } else {
            self.program.clone()
        };
        if seconds > LONG_PROGRAM {
            self.long_count += 1;
            self.long_seconds += seconds;
            self.excerpt(&format!("{name}: {line}"));
        }
        if seconds >= 1.0 {
            let counts = counts.trim_start_matches("test result: ").trim_end_matches([' ', ';']);
            let one = Hotspot {
                kind: Kind::TestProgram,
                name,
                seconds: seconds as u64,
                detail: cut(counts),
            };
            add(&mut self.programs, MOST_PROGRAMS, one);
        }
    }

    /// A program that says its result has ended all its tests. Those called slow that had no line of their own (terse
    /// output has none) ended before this one, and took no longer than their program.
    fn ended(&mut self, ok: bool, program_seconds: f64, time: Option<f64>) {
        let mut names: Vec<String> = self
            .running
            .iter()
            .filter(|(_, (_, program))| *program == self.program)
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        let outcome = if ok {
            "finished, at most this long"
        } else {
            "ended, passed or failed, at most this long"
        };
        for name in names {
            if let Some((warned, program)) = self.running.remove(&name) {
                let seconds = since_warned(warned, time).min(program_seconds);
                self.slow_test(name, seconds as u64, &program, outcome);
            }
        }
    }

    fn test(&mut self, line: &str, time: Option<f64>) {
        if let Some((name, _)) = line.split_once(" has been running for over ") {
            if self.running.len() < MOST_RUNNING {
                self.running.insert(cut(name), (time, self.program.clone()));
                if self.running.len() <= 30 {
                    self.excerpt(&format!("test {line}"));
                }
            }
        } else if !self.running.is_empty()
            && let Some((name, outcome)) = line.split_once(" ... ")
            && let Some((name, (warned, program))) = self
                .running
                .remove_entry(&cut(name.strip_suffix(" - should panic").unwrap_or(name)))
        {
            self.slow_test(name, since_warned(warned, time) as u64, &program, outcome);
        }
    }

    fn slow_test(&mut self, name: String, seconds: u64, program: &str, outcome: &str) {
        let detail = if program.is_empty() {
            format!("ran over 60 s, {outcome}")
        } else {
            format!("in {program}, {outcome}")
        };
        let one = Hotspot {
            kind: Kind::SlowTest,
            name,
            seconds,
            detail: cut(&detail),
        };
        add(&mut self.slow, MOST_SLOW, one);
    }

    fn build(&mut self, line: &str) {
        let Some((profile, time)) = line.rsplit_once(" in ") else {
            return;
        };
        if !profile.contains("target(s)") {
            return;
        }
        let Some(seconds) = took(time) else { return };
        self.excerpt(&format!("Finished {line}"));
        let profile = profile.split(" [").next().unwrap_or(profile);
        let profile = profile.split(" profile").next().unwrap_or(profile).trim_matches('`');
        let detail = if self.command.is_empty() {
            "cargo's own time for this build".to_string()
        } else {
            format!("in the step that runs: {}", self.command)
        };
        if seconds >= 10.0 {
            let one = Hotspot {
                kind: Kind::Build,
                name: cut(&format!("cargo build, {profile} profile")),
                seconds: seconds as u64,
                detail,
            };
            add(&mut self.builds, MOST_BUILDS, one);
        }
    }

    pub fn finish(mut self) -> LogReport {
        // Still running when the log ends: as long as from the warning to the last line.
        let end = self.last.as_ref().map(|(t, _)| *t);
        let mut left: Vec<_> = std::mem::take(&mut self.running).into_iter().collect();
        left.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, (warned, program)) in left {
            self.slow_test(name, since_warned(warned, end) as u64, &program, "never finished");
        }
        let mut summary = String::new();
        if self.program_count > 0 {
            summary = format!(
                "{} test programs ran one after another, {} together",
                self.program_count,
                duration(self.program_seconds as u64)
            );
            if self.long_count > 0 {
                summary += &format!(
                    "; {} of them took over 5 minutes each, {} together",
                    self.long_count,
                    duration(self.long_seconds as u64)
                );
            }
            summary += ".";
        }
        let mut hotspots = self.programs;
        for one in self.slow.into_iter().chain(self.builds).chain(self.gaps) {
            add(&mut hotspots, usize::MAX, one);
        }
        LogReport {
            hotspots,
            summary,
            excerpts: self.excerpts,
        }
    }
}
