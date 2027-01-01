//! Dedicated admission controller. No SSH, ordinary workers, tenant source or commands here.
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use blake2::{Blake2s256, Digest};
use serde::Deserialize;
use tiny_http::{Header, Method, Request, Response, Server};

const LIVE: Duration = Duration::from_secs(30);
const HOLD: Duration = Duration::from_secs(90);
const CLAIMED: Duration = Duration::from_secs(1260);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    client_token: String,
    worker: Vec<Registration>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    id: String,
    token: String,
    slots: usize,
}

type Key = [u8; 32];

fn key(token: &str) -> Key {
    Blake2s256::digest(token.as_bytes()).into()
}

struct Lease {
    expires: Instant,
    claimed: bool,
}

struct Worker {
    name: String,
    key: Key,
    slots: usize,
    seen: Option<Instant>,
    untracked: usize,
    leases: HashMap<String, Lease>,
}

struct Pool {
    client: Key,
    workers: Vec<Worker>,
}

impl Pool {
    fn parse(settings: &str) -> Result<Self> {
        // The TOML diagnostic can quote the offending line, which could contain a credential.
        let cfg: Config = toml::from_str(settings).map_err(|_| anyhow!("invalid isolated pool configuration"))?;
        ensure!(
            (1..=256).contains(&cfg.worker.len()),
            "expected 1 to 256 isolated workers"
        );
        let mut keys = HashSet::new();
        let mut ids = HashSet::new();
        let mut register = |token: &str| -> Result<Key> {
            ensure!(
                (32..=512).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()),
                "expected strong printable ASCII credentials"
            );
            let hash = key(token);
            ensure!(keys.insert(hash), "each participant needs its own credential");
            Ok(hash)
        };
        let client = register(&cfg.client_token)?;
        let mut workers = Vec::new();
        for r in cfg.worker {
            ensure!((1..=100).contains(&r.slots), "expected 1 to 100 slots per worker");
            ensure!(
                (1..=64).contains(&r.id.len())
                    && r.id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    && ids.insert(r.id.clone()),
                "invalid or duplicate worker ID"
            );
            workers.push(Worker {
                name: r.id,
                key: register(&r.token)?,
                slots: r.slots,
                seen: None,
                untracked: 0,
                leases: HashMap::new(),
            });
        }
        Ok(Self { client, workers })
    }

    fn handle(&mut self, now: Instant, path: &str, token: &str, lease: &str, busy: &str) -> Result<String, u16> {
        let auth = key(token);
        if path == "/v1/isolated-studio/lease" {
            if auth != self.client {
                return Err(401);
            }
            for worker in &mut self.workers {
                worker.leases.retain(|_, l| l.expires > now);
            }
            let w = self
                .workers
                .iter_mut()
                .filter(|w| {
                    w.seen.is_some_and(|seen| now.duration_since(seen) < LIVE) && w.untracked + w.leases.len() < w.slots
                })
                .min_by_key(|w| (w.untracked + w.leases.len()) * 1000 / w.slots)
                .ok_or(429u16)?;
            let mut raw = [0u8; 16];
            getrandom::fill(&mut raw).map_err(|_| 503u16)?;
            let bytes = u128::from_be_bytes(raw);
            let id = format!("{bytes:032x}");
            w.leases.insert(
                id.clone(),
                Lease {
                    expires: now + HOLD,
                    claimed: false,
                },
            );
            return Ok(serde_json::json!({"worker":w.name,"lease":id}).to_string());
        }
        let w = self.workers.iter_mut().find(|w| w.key == auth).ok_or(401u16)?;
        w.leases.retain(|_, l| l.expires > now);
        match path {
            "/v1/isolated-studio/heartbeat" => {
                let jobs = busy.parse::<usize>().ok().filter(|n| *n <= w.slots).ok_or(400u16)?;
                // A restart forgets old permits. Keep accounting for the VMs the worker still has.
                w.untracked = jobs.saturating_sub(w.leases.values().filter(|l| l.claimed).count());
                w.seen = Some(now);
            }
            "/v1/isolated-studio/claim" => {
                let l = w.leases.get_mut(lease).filter(|l| !l.claimed).ok_or(409u16)?;
                l.claimed = true;
                l.expires = now + CLAIMED;
            }
            "/v1/isolated-studio/finish" => {
                if !w.leases.get(lease).is_some_and(|l| l.claimed) {
                    return Err(409);
                }
                w.leases.remove(lease);
            }
            _ => return Err(404),
        }
        Ok("{}".into())
    }

    fn respond(&mut self, request: Request) {
        let header = |name: &'static str| {
            let mut matching = request.headers().iter().filter(|h| h.field.equiv(name));
            let value = matching.next()?.value.as_str();
            matching.next().is_none().then_some(value)
        };
        let result = if request.method() != &Method::Post
            || request.body_length().unwrap_or_default() > 0
            || request.headers().iter().any(|h| h.field.equiv("Transfer-Encoding"))
        {
            Err(400)
        } else if let Some(token) = header("Authorization").and_then(|auth| auth.strip_prefix("Bearer ")) {
            self.handle(
                Instant::now(),
                request.url(),
                token,
                header("X-OpenRunner-Lease").unwrap_or(""),
                header("X-OpenRunner-Busy").unwrap_or(""),
            )
        } else {
            Err(401)
        };
        let (status, body) = match result {
            Ok(body) => (200, body),
            Err(status) => (status, "{}".into()),
        };
        let response = Response::from_string(body)
            .with_status_code(status)
            .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
        let _ = request.respond(response);
    }
}

pub fn serve(config: &Path, listen: SocketAddr) -> Result<()> {
    ensure!(
        listen.ip().is_loopback(),
        "put a private HTTPS proxy in front of this loopback service"
    );
    let mut pool = Pool::parse(&std::fs::read_to_string(config)?)?;
    let server = Server::http(listen).map_err(|e| anyhow!("cannot bind isolated pool: {e}"))?;
    eprintln!("Open Runner isolated Studio coordinator on {listen}");
    // All operations are bounded metadata changes. Serializing them gives each slot one owner.
    for request in server.incoming_requests() {
        pool.respond(request);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    const CLIENT: &str = "test-client-0000000000000000000000000000000";
    const EAST: &str = "test-worker-east-00000000000000000000000000";
    const WEST: &str = "test-worker-west-00000000000000000000000000";
    const LEASE: &str = "/v1/isolated-studio/lease";
    const CLAIM: &str = "/v1/isolated-studio/claim";
    const FINISH: &str = "/v1/isolated-studio/finish";
    const HEART: &str = "/v1/isolated-studio/heartbeat";

    fn config() -> String {
        format!(
            r#"client_token="{CLIENT}"
            [[worker]]
            id="east"
            token="{EAST}"
            slots=1
            [[worker]]
            id="west"
            token="{WEST}"
            slots=1"#
        )
    }

    fn pool() -> Pool {
        Pool::parse(&config()).unwrap()
    }

    fn take(p: &mut Pool, now: Instant, worker: &str) -> String {
        let body = p.handle(now, LEASE, CLIENT, "", "").unwrap();
        let data: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(data["worker"], worker);
        data["lease"].as_str().unwrap().to_string()
    }

    #[test]
    fn leases_need_live_compatible_capacity_and_are_claimed_only_once() {
        let now = Instant::now();
        let mut p = pool();
        assert_eq!(p.handle(now, LEASE, CLIENT, "", ""), Err(429));
        p.handle(now, HEART, EAST, "", "0").unwrap();
        let id = take(&mut p, now, "east");
        assert_eq!(p.handle(now, LEASE, CLIENT, "", ""), Err(429));
        assert_eq!(p.handle(now, CLAIM, WEST, &id, ""), Err(409));
        assert_eq!(p.handle(now, FINISH, EAST, &id, ""), Err(409));
        p.handle(now, CLAIM, EAST, &id, "").unwrap();
        assert_eq!(p.handle(now, CLAIM, EAST, &id, ""), Err(409));
        p.handle(now, HEART, WEST, "", "0").unwrap();
        take(&mut p, now, "west");
        p.handle(now, FINISH, EAST, &id, "").unwrap();
        assert_eq!(p.handle(now, CLAIM, EAST, &id, ""), Err(409));
        take(&mut p, now, "east");
    }

    #[test]
    fn drops_stale_workers_and_expired_permits_and_counts_untracked_running_jobs() {
        let now = Instant::now();
        let mut p = pool();
        p.handle(now, HEART, EAST, "", "1").unwrap();
        assert_eq!(p.handle(now, LEASE, CLIENT, "", ""), Err(429));
        p.handle(now, HEART, EAST, "", "0").unwrap();
        assert_eq!(p.handle(now + LIVE, LEASE, CLIENT, "", ""), Err(429));
        let now = now + LIVE;
        p.handle(now, HEART, EAST, "", "0").unwrap();
        let id = take(&mut p, now, "east");
        assert_eq!(p.handle(now + HOLD, CLAIM, EAST, &id, ""), Err(409));
        let now = now + HOLD;
        p.handle(now, HEART, EAST, "", "0").unwrap();
        let id = take(&mut p, now, "east");
        p.handle(now, CLAIM, EAST, &id, "").unwrap();
        p.handle(now + CLAIMED, HEART, EAST, "", "0").unwrap();
        take(&mut p, now + CLAIMED, "east");
    }

    #[test]
    fn credentials_are_scoped_and_invalid_config_never_echoes_a_key() {
        assert!(Pool::parse(&config().replace(WEST, EAST)).is_err());
        assert!(Pool::parse(&config().replace("west\"", "east\"")).is_err());
        assert!(Pool::parse(&config().replace("slots=1", "slots=0")).is_err());
        let err = Pool::parse(&config().replace("client_token", "password"))
            .err()
            .unwrap();
        assert!(!err.to_string().contains(CLIENT));
        let mut p = pool();
        let now = Instant::now();
        assert_eq!(p.handle(now, HEART, CLIENT, "", "0"), Err(401));
        assert_eq!(p.handle(now, LEASE, EAST, "", ""), Err(401));
        assert_eq!(p.handle(now, HEART, EAST, "", "2"), Err(400));
    }

    #[test]
    fn loopback_api_takes_metadata_only() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let mut p = pool();
        let mut send = |path: &str, token: &str, body: &str| {
            let mut socket = TcpStream::connect(addr).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            write!(socket,"POST {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nX-OpenRunner-Busy: 0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            p.respond(server.recv_timeout(Duration::from_secs(3)).unwrap().unwrap());
            let mut answer = String::new();
            socket.read_to_string(&mut answer).unwrap();
            answer
        };
        assert!(send(HEART, EAST, "").starts_with("HTTP/1.1 200"));
        assert!(send(LEASE, CLIENT, "{}").starts_with("HTTP/1.1 400"));
        assert!(send(LEASE, CLIENT, "").contains("\"worker\":\"east\""));
        assert!(send(LEASE, CLIENT, "").starts_with("HTTP/1.1 429"));
    }
}
