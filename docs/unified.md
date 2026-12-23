# One interface for three report types

Use the same commands for a decision, an agent run or a service offer.
The caller explicitly selects the local profile. A peer can only negotiate
a compatible binding and limit. It cannot install executable code.

```mermaid
flowchart LR
    App[Agent or Studio] --> Profile[Local profile validator]
    Peer[Authenticated peer capabilities] --> Session
    Profile --> Session[Session for one operation]
    Session --> Format{Binding}
    Format --> MCP[MCP tool result]
    Format --> A2A[A2A data part]
    Format --> Kafka[Kafka value]
    Format --> Chaski[Chaski payload]
    Format --> Check[Decode and verify before returning bytes]
```

## Try an AIDE snapshot

```sh
cargo build --locked --release
bin=target/release/ai-native-protocol
"$bin" catalog
"$bin" --profile live describe > peer.json
"$bin" --profile live pack-for peer.json < examples/live.json |
  "$bin" --profile live bridge mcp@2025-11-25 kafka-value@1 |
  "$bin" --profile live unpack kafka-value@1 |
  "$bin" inspect-run
```

The local example advertises MCP first. Substitute a file exported by
AIDE under Run → Agent Live Studio → Export ANP snapshot. An actual
receiver supplies its own capability document. Check the selected binding
with `"$bin" --profile live negotiate < peer.json` before choosing the
source argument to bridge. The CLI example only converts payload formats.

## Reuse a process from any language

```sh
"$bin" --profile offer describe > offers-peer.json
cat examples/offer.json examples/offer.json |
  "$bin" --profile offer pipe offers-peer.json
python3 examples/pipe.py "$bin"
```

Use one UTF-8 JSON record per line, LF or CRLF. Pretty-printed multiline
input must first be compacted. Each valid line produces one compact wire
record, flushed immediately. An invalid line ends the process with a
nonzero exit code. Earlier output remains valid. Read stdout concurrently
or alternate writing and reading single lines to avoid filling OS pipes.
The output is encoded data. Delivery, acknowledgments and retry safety
belong to the caller. Use a fresh process when peer capabilities change.

## Embed in Rust

```rust
use ai_native_protocol::{Profile, Result};
fn example() -> Result<()> {
    let profile = Profile::named("live")?;
    let session = profile.session(&profile.describe().to_string())?;
    let wire = session.pack(include_str!("../examples/live.json"))?;
    let payload = session.unpack(&wire)?;
    assert!(ai_native_protocol::live::inspect(payload).is_ok());
    Ok(())
}
```

The borrowed decoded payload lives as long as its input buffer. Sessions
cache the negotiated binding and effective limit only. Scope a session
to one authenticated peer, connection, operation and policy revision.
Discard it on changes or revocation. Every message still undergoes profile
and envelope validation. No global cache of peer data is maintained.

## Local measurements

Linux x86-64, release build, single shared host. The CLI experiment sends
100 identical offer reports and verifies byte equality. Across three runs,
the median was 286.87 ms with 100 process launches and 5.32 ms using one
pipe. These totals include process startup and file handling.

Run `cargo run --release --locked --example sessions` for in-process
measurements. For each format, the example checks output equality, warms
up and alternates execution order over seven pairs of 2,000 records.
The table shows medians of three runs in nanoseconds per pack operation.
Both columns use the updated implementation. Fresh parses a capability
document per call. Reused holds a prepared session.

| Profile | Binding | Fresh | Reused |
|---|---|---:|---:|
| decision | MCP | 26879 | 30816 |
| decision | A2A | 15861 | 14500 |
| decision | Kafka | 11970 | 11530 |
| decision | Chaski | 9514 | 9101 |
| live | MCP | 25949 | 24894 |
| live | A2A | 19560 | 20173 |
| live | Kafka | 13085 | 12415 |
| live | Chaski | 14051 | 13873 |
| offer | MCP | 12095 | 13490 |
| offer | A2A | 6489 | 5735 |
| offer | Kafka | 5197 | 5148 |
| offer | Chaski | 4774 | 6204 |

Reuse was faster in eight cases and slower in four. Host contention,
allocation costs and payload size affect these figures. The measurements
exclude sockets, model inference, broker persistence and delivery.
