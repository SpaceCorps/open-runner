use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

use anthropic_call::{post, url};

#[test]
fn only_this_computer_may_stand_in_for_anthropic() {
    assert_eq!(url(None).unwrap(), "https://api.anthropic.com/v1/messages");
    assert_eq!(url(Some("")).unwrap(), "https://api.anthropic.com/v1/messages");
    assert!(url(Some("http://127.0.0.1:8123/v1/messages")).is_ok());
    assert!(url(Some("http://localhost/x")).is_ok());
    for bad in [
        "https://evil.example/v1/messages",
        "http://127.0.0.1.evil.example/x",
        "http://localhost@evil.example/x",
        "http://127.0.0.1:80@evil.example/x",
        "http://localhost:1/\"\nurl = \"http://evil",
    ] {
        assert!(url(Some(bad)).is_err(), "{bad}");
    }
    assert!(post("https://evil.example/", "sk-ant-test", &[], "{}").is_err());
}

#[test]
fn the_key_and_body_arrive_and_the_status_comes_back() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}/v1/messages", server.local_addr().unwrap().port());
    let asked = std::thread::spawn(move || {
        let (stream, _) = server.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse().unwrap();
            }
            head += &line;
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let answer = "{\"error\":1}";
        write!(
            reader.get_mut(),
            "HTTP/1.1 429 Too Many\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        )
        .unwrap();
        (head, String::from_utf8(body).unwrap())
    });
    let url = url(Some(&address)).unwrap();
    let sent = "{\"a\":\"line\\nbreak é\"}";
    let (status, answer) = post(&url, "sk-ant-secret-key", &[("anthropic-version", "2026-10-21")], sent).unwrap();
    assert_eq!((status, answer.as_str()), (429, "{\"error\":1}"));
    let (head, body) = asked.join().unwrap();
    assert!(head.contains("x-api-key: sk-ant-secret-key"), "{head}");
    assert!(head.contains("anthropic-version: 2026-10-21"), "{head}");
    assert!(head.contains("content-type: application/json"), "{head}");
    assert_eq!(body, sent);
}
