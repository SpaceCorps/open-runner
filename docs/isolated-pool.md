# Isolated Studio workers

`open-runner isolated-pool` is a private coordinator for disposable Studio
workers. This command runs independently of the SSH coordinator, ordinary
workers and web page. It accepts no commands, source, paths or project names.
It grants a single-use VM reservation and names the worker. Studio keeps the
queue, project rank, billing and fallback decisions. Studio sends the actual
build directly to the pinned HTTPS gateway for that worker.

## Deployment

Deploy **one** controller on a dedicated Linux host without an SSH runner
account, Docker socket or customer credentials. Put a private, authenticated
TLS proxy in front of the loopback listener. Allow inbound calls only from
the Studio backend and registered worker hosts. Limit connections and headers,
reject request bodies, disable redirects, caching, header logging and retries.
Leave the controller and worker hosts isolated from internal networks.

Use separate random secrets, at least 32 bytes each encoded as hex. Store the
following TOML as a mode 0600 service credential. Replace the placeholders.

```toml
client_token = "<random Studio client token>"

[[worker]]
id = "east"
slots = 2
token = "<random east worker token>"

[[worker]]
id = "west"
slots = 1
token = "<random west worker token>"
```

```sh
open-runner isolated-pool --config /etc/open-runner/isolated.toml --listen 127.0.0.1:7886
```

Use the Studio disposable Kata worker gateway on dedicated, verified KVM
hosts. Configure its pool URL and corresponding worker token. Match its
slot limit to the registration. Each heartbeat authenticates with that
worker's own token. Use the client token on Studio and explicitly map each
configured worker ID to its private HTTPS gateway there. Only the operator
can set the source destination. A worker cannot advertise a URL or slots.

## Protocol

All routes start with `/v1/isolated-studio/`. Send a bodyless POST with
`Authorization: Bearer <secret>`. Successful responses are JSON, usually
`{}`. Secrets and leases must stay out of logs.

| Route | Caller | Meaning |
| --- | --- | --- |
| `heartbeat` | Worker | Send `X-OpenRunner-Busy` with the current number of in-flight jobs every ten seconds. |
| `lease` | Studio | Ask for one slot. Returns `{"worker":"east","lease":"<32 lowercase hex digits>"}` or HTTP 429 if full or offline. |
| `claim` | Worker | Send `X-OpenRunner-Lease` with the lease provided as the Studio request's bearer credential. Start a VM only after a 200. |
| `finish` | Worker | Send the same lease header when execution ends, even on failure. |

Each registration gets 1 to 100 slots. The coordinator chooses the least
occupied live worker as a fraction of configured slots. After 30 seconds of
silence a worker is ineligible. An unclaimed lease expires after 90 seconds.
Claimed slots expire after 1,260 seconds, beyond the gateway's 1,200 second
deadline. A replay, expired grant or wrong worker returns 409. Worker-side
admission must independently enforce capacity, runtime and guest isolation.

Pool state is in memory. A restart invalidates old unclaimed leases. Workers
keep running accepted jobs and report their occupancy on the next heartbeat.
A missed finish can temporarily reduce capacity until expiry. Do not retry
accepted work on a transport error. Drain before changing a registration,
rotating credentials or restarting. No ordinary SSH worker can fill these
slots. No ordinary job can claim one.

The Rust tests exercise the HTTP protocol on loopback, authentication,
capacity, timeouts, restarts and single-use claims without contacting workers.
Run `build-auto -- cargo test --locked -p open-runner isolated::` from the
repository root. Verify an actual disposable VM, proxy and firewall separately
before accepting customer builds.
