# Connect agents and verify sessions

Run commands from the checkout. Use Python 3.10+, OpenSSL, Rust and Cargo.
The Python client uses the standard library. The protocol package stays at 0.2.0.

## Run automatically

```sh
bash skills/ai-native-protocol/scripts/verify.sh
# Also check Java 17, Go, Node and TypeScript. npm ci refreshes local dependencies.
ANP_ALL_SDKS=1 bash skills/ai-native-protocol/scripts/verify.sh
```

The default checks run Rust tests, negotiate all three reference hello formats,
disconnect a local TLS server, reconnect a reader and exercise a simulated
Studio API. The full check adds 150 frame exchanges across five languages.
Full checks require Maven, JDK 17+, Go, npm and Node. They also run nine
TLS session exchanges and three rejection cases, plus the [federated market](federation.md).
To include the actual compiled AIDE Studio handler, set AIDE_LIVE_MODULE
to the absolute path of packages/studio/dist/live.js. The test substitutes
the Ollama response and wraps the handler in a test HTTP server.

To install for Codex, copy the entire [skill directory](../skills/ai-native-protocol/)
into your skills directory. Keep the source checkout available.

```sh
dest="${CODEX_HOME:-$HOME/.codex}/skills"
mkdir -p "$dest"
test ! -e "$dest/ai-native-protocol" && cp -R skills/ai-native-protocol "$dest/"
```

In a new session ask the agent to “Use $ai-native-protocol on this checkout,
run full SDK verification, diagnose failures and report what remains untested.”
The script can also run directly in CI without installing the skill.

## Exchange a snapshot between two hosts

Use a dedicated test CA and separate server and client certificates with
appropriate TLS usage. The server certificate must cover the DNS name used
by the reader. Keep private keys outside the repository. Limit inbound TCP
9443 to the test client. The demo accepts any client trusted by that CA and
sends only the bundled fixture. Use separate authorization for real data.

On the server replace the sample address with its interface address.

```sh
PYTHONPATH=sdk/python python3 examples/session.py serve 192.0.2.10 ca.pem server.pem server.key
```

On the client use the same checkout revision and a hostname resolving to the server.

```sh
cargo build --locked
export PYTHONPATH=sdk/python
python3 examples/session.py read agent.example.org ca.pem client.pem client.key |
  "${CARGO_TARGET_DIR:-target}/debug/ai-native-protocol" inspect-run
```

Alternatively run `bash tools/check-remote.sh agent.example.org ca.pem client.pem client.key`
from the repository root. The script builds the validator and checks the
response against the bundled fixture. Record the two host identities separately.

Expect demo-42, sequence 5, completed. Stop the demo server with Ctrl+C.
For certificate failures check the CA, validity and DNS name. For incompatible
hello errors check profile, operation and ordered requirements on both ends.

## Discover and reconnect

```python
import asyncio, ssl
from anp_session import discover, subscribe

async def main():
    ctx = ssl.create_default_context(cafile="ca.pem")
    ctx.load_cert_chain("client.pem", "client.key")
    peer = ("agent.example.org", 9443)
    limits = await discover([peer], ctx, 2)
    if limits[peer] is None:
        raise RuntimeError("peer unavailable or incompatible")
    async for record in subscribe(peer, ctx, 2, 42, retries=3):
        print(len(record))
        break  # the demo sends one snapshot per connection

asyncio.run(main())
```

Discovery probes up to 64 configured endpoints. It opens a real connection
and closes after hello. Use only with services where probing is safe.
Code 1 carries decisions, 2 snapshots, 3 fixed-price offers. See
[service negotiation](SERVICE-OFFERS.md) before handling offers.
Use one reader per stream and discard the session on framing errors.
Reconnect negotiates again after transport loss with a finite retry budget.
The raw subscription has no durable cursor. Validate each snapshot, compare its run ID and
previous event prefix, ignore exact duplicates and reject divergent histories.
Never resend a command merely because a connection dropped.

## Integrate Agent Live Studio

Supply AIDE_ORIGIN and AIDE_TOKEN through the host environment. Use HTTPS
or loopback HTTP. Use a worker thread when calling the synchronous adapter
from an asyncio application.

```python
import json, os, subprocess
from anp_studio import Studio

studio = Studio(os.environ["AIDE_ORIGIN"], os.environ["AIDE_TOKEN"])
snapshot = studio.snapshot()
if snapshot:
    binary = os.path.join(os.getenv("CARGO_TARGET_DIR", "target"), "debug/ai-native-protocol")
    subprocess.run([binary, "inspect-run"], input=json.dumps(snapshot).encode(), check=True)
    # Only after explicit authorization for the current run and step:
    # studio.command("cancel", snapshot["run"], snapshot["events"][-1]["step"])
```

The adapter reads GET /api/live and posts approve or cancel with run and step.
On HTTP 409 refresh the snapshot and request a new decision. Never replay a POST
automatically. Task text and outputs are excluded from the exported snapshot.
Use studio.start(steps) to submit an authorized workflow and obtain the run ID.
Each step contains agent, model and task. This may invoke a real model.
The optional handler test covers start, wait, approve, complete and cancel.
It does not exercise browser authentication or an actual model.
See [federation](federation.md) for capability lookup and service offers.

## Recover live progress after a restart

Python clients can keep an optional SQLite checkpoint per authenticated
source and run ID. Build the Rust CLI first and set PYTHONPATH=sdk/python.
Run the following inside an async function with the endpoint and verified
TLS context from the discovery example. Use a persistent private directory.

```python
import os
from anp_recovery import Checkpoints

validator = os.path.join(os.getenv("CARGO_TARGET_DIR", "target"),
                         "debug", "ai-native-protocol")
cursor = Checkpoints("live-progress.db", validator)

async def handle(snapshot, pending):
    for event in pending:
        print(snapshot["run"], event["seq"], event["kind"])

await cursor.consume(peer, ctx, 42, "trusted-studio-A", handle, retries=3)
```

Bind the source label to a verified identity and stream in your configuration.
Do not use a label supplied by an event. Use one active consumer per source.
On restart point the client at the same database. The provider must resend
a full snapshot. Each snapshot is checked with the Rust CLI. Exact duplicates
and older matching prefixes are skipped. Changed agent lists or conflicting
events fail the subscription without advancing progress. Handler exceptions
propagate so the host can restart or investigate.

The checkpoint advances after the handler returns. A crash between an
external effect and the SQLite commit can repeat work. Deduplicate effects
using source, run and sequence. This stores complete snapshots until the
operator removes them. Plan retention accordingly. This is application-level
recovery, with a validator subprocess per check. It does not restore a TLS
connection or replay approvals.

Run `PYTHONPATH=sdk/python python3 sdk/tests/recovery.py` to simulate a
failed handler and a restart with a fresh consumer on the same database.

## Share live progress across SDKs in 0.2.0

Go, Java and Node can reuse the Python SQLite checkpoint implementation.
Install Python 3.10+ with SQLite and keep sdk/python together. Supply trusted
absolute paths to anp_recovery.py, the database and the compiled Rust CLI.
The helper runs locally via python3 for each check. These optional adapters
favor compatibility over throughput. Basic TLS sessions do not require Python.

| SDK | Constructor | Pending event count | Commit after successful handling |
|---|---|---|---|
| Go | an.Checkpoints{Helper: script, Database: db, Validator: cli, Principal: source} | c.Pending(ctx, data) | c.Acknowledge(ctx, data) |
| Java | new AnpCheckpoints(script, db, cli, source) | c.pending(data) | c.acknowledge(data) |
| Node | new Checkpoints(script, db, cli, source) | await c.pending(data) | await c.acknowledge(data) |

Use the original complete UTF-8 snapshot bytes for both calls. If pending
returns zero, skip the record. Otherwise handle only the last N events and
acknowledge the same bytes. Never advance after a handler error. Stop the old
consumer before starting a replacement with the same database and principal.
The SDK checks pass successive event prefixes through Node, Go and Java.
