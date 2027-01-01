use anyhow::bail;
use obop_metrics::{Connection, Job, Price, samples};

const PRICE: Price = Price {
    per_minute: 0.012,
    vcpus: 2.0,
};

fn job(id: &'static str, ended: u64, cpu_seconds: Option<f64>) -> Job<'static> {
    Job {
        id,
        owner: "acme",
        project: "",
        started: ended - 90,
        ended,
        cpu_seconds,
    }
}

#[test]
fn a_job_is_three_counters_of_its_organization() {
    let sent: Vec<serde_json::Value> = samples(&job("a", 1000, Some(600.0)), PRICE)
        .iter()
        .map(|(_, s)| serde_json::from_str(s).unwrap())
        .collect();
    let names: Vec<_> = sent.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["jobs", "cpu_seconds", "cost_usd"]);
    assert_eq!(sent[2]["tags"]["org"], "acme");
    assert_eq!(sent[2]["tags"]["pricing_model"], "2");
    assert!((sent[2]["value"].as_f64().unwrap() - 0.06).abs() < 1e-9);
    assert!(sent[2]["tags"].get("project").is_none());
    let mine = Job {
        project: "Shop",
        ..job("c", 1000, None)
    };
    let tagged: serde_json::Value = serde_json::from_str(&samples(&mine, PRICE)[0].1).unwrap();
    assert_eq!(tagged["tags"], serde_json::json!({"org": "acme", "project": "Shop"}));
    // Without a measurement it is only counted.
    assert_eq!(samples(&job("b", 1000, None), PRICE).len(), 1);
}

#[test]
fn each_is_sent_once_and_only_what_ended_since() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metrics.json");
    assert!(Connection::load(&path).unwrap().is_none());
    let mut c = Connection::new("https://obop.test/hooks/observe/1", "secret", 500).unwrap();
    let jobs = [job("old", 400, None), job("new", 600, Some(1.0))];

    let mut left = 1;
    let (sent, result) = c.send(&jobs, PRICE, |_| {
        if left == 0 {
            bail!("down");
        }
        left -= 1;
        Ok(())
    });
    assert_eq!(sent, 1);
    assert!(result.is_err());
    c.save(&path).unwrap();

    let mut c = Connection::load(&path).unwrap().unwrap();
    assert_eq!(c.send(&jobs, PRICE, |_| Ok(())).0, 2);
    assert_eq!(c.send(&jobs, PRICE, |_| Ok(())).0, 0);
}

#[test]
fn what_would_break_curls_settings_is_refused() {
    assert!(Connection::new("ftp://x", "k", 0).is_err());
    assert!(Connection::new("https://x", "k\"\nurl = y", 0).is_err());
    assert!(Connection::new("https://x", "", 0).is_err());
}

#[test]
fn curl_delivers_the_sample_with_the_key() {
    use std::io::{Read, Write};

    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/hooks/observe/1", server.local_addr().unwrap());
    let heard = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut request = String::new();
        let mut buffer = [0; 1024];
        while !request.ends_with('}') {
            let n = stream.read(&mut buffer).unwrap();
            assert!(n > 0, "cut off: {request}");
            request.push_str(std::str::from_utf8(&buffer[..n]).unwrap());
        }
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
        request
    });
    let mut c = Connection::new(&url, "secret", 0).unwrap();
    let (sent, result) = c.deliver(&[job("a", 1000, None)], PRICE);
    result.unwrap();
    assert_eq!(sent, 1);
    let request = heard.join().unwrap();
    assert!(request.contains("Authorization: Bearer secret"));
    let body = request.split("\r\n\r\n").nth(1).unwrap();
    let sample: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(sample["name"], "jobs");
    assert_eq!(sample["tags"]["org"], "acme");
}

#[test]
fn shared_price_vectors_match_the_web() {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../web/src/pricing-cases.json")).unwrap();
    for row in rows {
        let price = Price {
            per_minute: row["rate"].as_f64().unwrap(),
            vcpus: row["vcpus"].as_f64().unwrap(),
        };
        let actual = price.quote(row["cpu"].as_f64(), row["seconds"].as_u64().unwrap());
        match (actual, row["expected"].as_f64()) {
            (None, None) => {}
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-10, "{row}: {a} != {b}"),
            _ => panic!("{row}: {actual:?}"),
        }
    }
    assert_eq!(PRICE.quote(Some(f64::NAN), 90), None);
}
