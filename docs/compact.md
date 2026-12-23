# Optional compact streams and validation latency

Use the existing v1 streams for the four non-Rust framing SDKs. Enable the
Rust feature `compact` for v2. This feature builds vendored Zstandard and
requires a C compiler. The package remains 0.1.0. There is no automatic
switch from an established v1 stream to v2.

## Try a local exchange

```sh
cargo build --locked --features compact
bin=target/debug/ai-native-protocol
"$bin" binary hello live auto > capabilities.json
"$bin" binary pack live auto capabilities.json 42 < examples/live.json > snapshot.bin
"$bin" binary unpack live auto capabilities.json 42 < snapshot.bin | "$bin" inspect-run
bash tools/compact-check.sh
```

Use an AIDE run export in place of examples/live.json. The example uses the
same capabilities on both sides. In service, exchange authenticated peer
documents. Select json2 for original UTF-8 bytes, packed to allow MessagePack,
or auto to also allow size-based compression. Avoid compression for sensitive
mixed-origin data. The negotiated format carries no permissions.

## Interoperability contract

The v2 libp2p stream names are /ai-native/bin/decision/2,
/ai-native/bin/live/2 and /ai-native/bin/offer/2. Open one substream per
profile. Both peers write the same u32-prefixed hello framing as in
[v1](binary.md). The JSON hello contains version 2, profile (the original
v1 profile descriptor with zlib false), and formats (three required booleans
msgpack, lz4 and zstd). Take the intersection of the booleans and the smaller
payload limit. Discard the session on policy, connection or identity change.

The 16-byte v1 layout is retained with these changes:

- Byte 2 is 2. The low five bits of byte 3 identify one of the three standard
  profiles. Bit 5 selects MessagePack. Bit 6 selects an LZ4 block without a
  length prefix and bit 7 selects a single Zstandard frame. Both compression
  bits together are invalid.
- Bytes 12–15 count the serialized body before compression. Enforce the
  negotiated size bound both there and on the reconstructed JSON.
- MessagePack uses named maps, lexicographically sorted UTF-8 field names
  and minimal integers. The decoder compares the canonical re-encoding.
  Expect equivalent JSON values after round trip. This format does not
  preserve original whitespace, field order or byte signatures. Use json2
  for exact bytes.
- The reference sender validates the profile, uses MessagePack only if
  smaller, then tries Zstandard level 1 from 4096 serialized bytes or
  LZ4 from 512 when available. Keep compressed bytes only when saving at
  least 1/16. These are sender heuristics, not learned thresholds.

## Priority and backpressure

Create one ai_native_p2p::scheduler::Scheduler per connection. Call submit
with the lane, channel, retained byte cost and job. A rejected submission
returns ownership for upstream backpressure. The byte limit counts queued
and active jobs. There are at most 4096 queued jobs. Use dispatch whenever
a slot opens. Each channel has at most one active job. The weighted rotation
is control, tokens, control, bulk, control, tokens, control. Empty or blocked
lanes are skipped. Weights apply to job count, not bytes.

Call finish once with the ticket and measured validation RTT, or None on
failure, cancellation or timeout. An RTT above the configured target or
failure halves the active window down to one. A window of successful
completions restores one slot, up to the configured maximum. Duplicate
completions are ignored. The application must supply deadlines and discard
streams with partial writes. This layer limits application concurrency while
TCP and QUIC retain their transport congestion controls.

## Reproduce the measurements

```sh
cargo run --release --locked --manifest-path p2p/Cargo.toml --features compact --example latency -- 10000
```

[Full CSV](benchmarks/validation-rtt.csv) from one Linux x86-64 loopback run.
The sample holds three concurrent substreams on one connection and allows
two outstanding jobs with a 5 ms feedback target and a 64 KiB budget.
It maps decisions to bulk, snapshots to tokens and offers to control.
Inputs are synthetic and intentionally repetitive. Each case discards
100 warmups per stream, then samples 10,000 acknowledgments per stream
(180,000 total measurements). The receiver validates each record and
returns a four-byte sequence number. Queue wait is separate from the RTT
which includes serialization, transport, validation and return. The ACK
does not confirm storage, model inference or external delivery.

For the 160-event snapshot the measurements in microseconds were:

| Transport | Policy | Frame bytes | P50 | P95 | P99 | P99.9 |
|---|---|---:|---:|---:|---:|---:|
| TCP/Yamux | json2 | 6924 | 87.8 | 100.9 | 109.5 | 165.4 |
| TCP/Yamux | packed | 4312 | 111.6 | 140.7 | 166.8 | 453.4 |
| TCP/Yamux | auto | 805 | 127.1 | 146.0 | 235.6 | 1646.2 |
| QUIC | json2 | 6924 | 81.8 | 96.8 | 102.5 | 120.9 |
| QUIC | packed | 4312 | 101.3 | 122.1 | 127.6 | 138.2 |
| QUIC | auto | 805 | 109.9 | 129.8 | 135.2 | 167.1 |

For this payload auto saved 88.4% of frame bytes. Prefer json2 for local
low-latency runs. Measure on the actual link before enabling compression.
The test is closed-loop on a single Tokio thread. Shared-host scheduling
can strongly affect tail samples. The data does not establish a distributed
production latency guarantee.
