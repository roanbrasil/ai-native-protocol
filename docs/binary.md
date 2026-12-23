# Native binary streams, version 1

An optional binary envelope carries the original validated UTF-8 JSON bytes.
This keeps the existing profile validators and removes repeated envelope
fields from each message. Version 1 is the frame version. The package remains
0.2.0 and the parent remains ai-native/0.1. Existing JSON bindings are unchanged.

## Local round trip

```sh
cargo build --locked
bin=target/debug/ai-native-protocol
"$bin" binary hello live zlib > live-peer.json
"$bin" binary pack live zlib live-peer.json 42 < examples/live.json > run.bin
"$bin" binary unpack live zlib live-peer.json 42 < run.bin | "$bin" inspect-run
```

Use plain instead of zlib to disable compression. This demonstration supplies
the same peer document to both sides. In a connection, send the local
document and use the authenticated remote document for negotiation.

## Wire contract

The first message in each direction is a four-byte big-endian length and a
UTF-8 JSON hello of at most 65536 bytes. See the CLI hello for the exact fields.
Both endpoints must agree on version, profile code, parent, profile, operation
and ordered requirements. Select the smaller positive max_bytes. Enable zlib
only if both booleans are true. Reject unknown fields. Negotiate again on
reconnect, identity, policy or capability changes. Data frames follow directly.

| Offset | Bytes | Meaning |
|---:|---:|---|
| 0 | 2 | ASCII AN |
| 2 | 1 | Version 1 |
| 3 | 1 | High bit indicates zlib, low seven bits are the profile code |
| 4 | 4 | Nonzero channel identifier |
| 8 | 4 | Body length on the wire |
| 12 | 4 | Original uncompressed byte count |
| 16 | variable | Body |

All integers are unsigned and big-endian. Channels are scoped to a stream.
The host determines the expected channel. Reject unexpected codes, channels,
versions, size mismatch, empty bodies or frames larger than 65536 bytes.
Check the original length against the negotiated limit before decompression.
The sender attempts independent zlib compression from 256 bytes and only
keeps smaller output. Receivers reject unnegotiated compression, expanded
wire bodies, truncated streams, trailing bytes and output size mismatches.
Use plain when record lengths are sensitive. Authorize the authenticated
peer for each stream and operation. A validated frame is not a delivery receipt.

| Code | Stream | Profile | Maximum body before compression |
|---:|---|---|---:|
| 1 | /ai-native/bin/decision/1 | decision | 16384 |
| 2 | /ai-native/bin/live/1 | live | 32768 |
| 3 | /ai-native/bin/offer/1 | offer | 16384 |

Codes 64–127 are for locally coordinated extensions. Install a trusted
validator through Profile::load and register it with Registry::register.
Choose a private stream name and negotiate the exact same contract on both
ends. Duplicate codes and profile/operation pairs fail. See
[the private adapter test](../tests/binary.rs). Network messages cannot
install validators or execute plugins.

## Rust and libp2p

```rust
use ai_native_protocol::{binary::Registry, Result};
fn example(data: &str) -> Result<()> {
    let registry = Registry::standard()?;
    let hello = registry.advertise(2, false)?;
    let codec = registry.negotiate(2, false, &hello)?;
    let frame = codec.encode(42, data)?;
    let mut buffer = Vec::new();
    frame.append_to(&mut buffer);
    assert_eq!(codec.decode(42, &buffer)?, data);
    Ok(())
}
```

The plain path borrows the payload. Profile validation still allocates.
Use ai_native_p2p::binary::send to write the header and body independently.
Flush after each latency-sensitive message or buffer several before flushing.
Receive into a reusable vector and call decode before reusing it. Set a
deadline and discard the entire substream on cancellation or framing failure.
[The multiplex example](../p2p/examples/multiplex.rs) opens all three stream
protocols before sending on one connection. It does not require a broker.

## Load test

```sh
cargo run --release --locked --manifest-path p2p/Cargo.toml --example multiplex -- 500000
```

One local x86-64 Linux run used 500,000 records per case, two million in
total. Three simultaneous streams replay fixed sample payloads with
incrementing channel IDs. Both ends validate profiles. The receiver checks
the expected ID and bytes on each frame, then returns a count per stream.
The timer begins after connection setup and includes stream negotiation,
buffered writes, reads, validation and final count confirmations.

| Loopback | zlib permitted | Frame bytes | Seconds | Records/s |
|---|---|---:|---:|---:|
| TCP + Noise + Yamux | no | 134000129 | 2.114 | 236574 |
| TCP + Noise + Yamux | yes | 91833378 | 7.756 | 64466 |
| QUIC | no | 134000129 | 2.127 | 235084 |
| QUIC | yes | 91833378 | 6.761 | 73951 |

Frame bytes include the binary header and exclude negotiation and transport
overhead. Compression reduced these bytes by 31.5% but consumed CPU.
The benchmark uses a single Tokio runtime on one host, without model
inference, disk persistence, per-message ACKs or network impairment.
It measures aggregate throughput only. Repeat on target hardware with
representative payloads before choosing the compression policy.
