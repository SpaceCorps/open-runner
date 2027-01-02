use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;

use github_fetch::{Client, Failure, Github};

/// Answers each connection in turn with the next answer, and returns the requests' heads.
fn serve(answers: Vec<String>) -> (String, JoinHandle<Vec<String>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", server.local_addr().unwrap().port());
    let heads = std::thread::spawn(move || {
        answers
            .into_iter()
            .map(|answer| {
                let (stream, _) = server.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    head += &line;
                }
                // A caller that has read enough hangs up.
                let _ = reader.get_mut().write_all(answer.as_bytes());
                head
            })
            .collect()
    });
    (address, heads)
}

fn answer(status: &str, more: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn a_log_is_followed_without_the_token() {
    let (blobs, blob_heads) = serve(vec![answer("200 OK", "", "one\r\ntwo\n")]);
    let to = format!("Location: {blobs}/blob?sig=abc%3D&x=1\r\n");
    let (api, api_heads) = serve(vec![answer("302 Found", &to, "")]);
    let mut lines = Vec::new();
    let more = Client::at(api, "ghp_secret".into())
        .log("repos/o/a/actions/jobs/1/logs", 1000, &mut |l| {
            lines.push(l.to_string())
        })
        .unwrap();
    assert!(!more);
    assert_eq!(lines, ["one", "two"]);
    assert!(api_heads.join().unwrap()[0].contains("Authorization: Bearer ghp_secret"));
    let blob = &blob_heads.join().unwrap()[0];
    assert!(blob.starts_with("GET /blob?sig=abc%3D&x=1 "), "{blob}");
    assert!(
        !blob.to_lowercase().contains("authorization") && !blob.contains("secret"),
        "{blob}"
    );
}

#[test]
fn a_long_log_is_cut() {
    let (blobs, blob_heads) = serve(vec![answer("200 OK", "", &"line\n".repeat(100_000))]);
    let (api, api_heads) = serve(vec![answer("302 Found", &format!("Location: {blobs}/b\r\n"), "")]);
    let mut count = 0;
    let more = Client::at(api, "t".into()).log("x", 500, &mut |_| count += 1).unwrap();
    assert!(more);
    assert_eq!(count, 100);
    api_heads.join().unwrap();
    blob_heads.join().unwrap();
}

#[test]
fn refusals_are_told_apart() {
    let (api, heads) = serve(vec![
        answer("403 Forbidden", "", "{\"message\":\"API rate limit exceeded\"}"),
        answer("403 Forbidden", "", "{\"message\":\"Resource not accessible\"}"),
        answer("404 Not Found", "", "{}"),
        answer("200 OK", "", "{\"a\":1}"),
        answer("302 Found", "Location: ftp://elsewhere/x\r\n", ""),
    ]);
    let github = Client::at(api, "t".into());
    assert_eq!(github.json("a"), Err(Failure::RateLimit));
    assert_eq!(github.json("b"), Err(Failure::Denied));
    assert_eq!(github.file("c"), Err(Failure::NotFound));
    assert_eq!(github.json("d"), Ok("{\"a\":1}".into()));
    assert!(matches!(github.log("e", 10, &mut |_| {}), Err(Failure::Other(_))));
    assert!(github.json("a\"b").is_err());
    let heads = heads.join().unwrap();
    assert!(heads[2].contains("application/vnd.github.raw+json"));
}
