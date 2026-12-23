# Rust and Go interoperability

From the repository root run `bash tools/interop.sh` with Rust stable, Go 1.27.5, Python 3 and GNU timeout. This loopback test uses an independent go-libp2p fixture bound to ephemeral ports. No daemon, external discovery or broker is required.

The Rust client negotiates the capability and custom echo protocols concurrently on one authenticated connection, rejects an unsupported version, drops another stream and checks ordered replies. Repeat on TCP/Noise/Yamux and QUIC v1. Finally a silent UDP socket exercises a 1.5 second dial deadline. The example drops the failed swarm before retrying TCP with the same local identity and pinned remote peer. This fallback only applies before application data is sent.

| Payload | Full frame in hex |
|---|---|
| A | 00 00 00 01 41 |
| BC | 00 00 00 02 42 43 |

A big-endian u32 counts payload bytes only. Frames are limited to 65536 bytes. The Go fixture implements capability advertisement and echo only.

## Concurrent echo benchmark

Run `ANP_ROUNDS=2000 bash tools/interop.sh`. Two streams each send one request at a time with 32 warmups. The shorter run can finish first. The client verifies every reply and reports nearest-rank round-trip percentiles in microseconds. Rate is the reciprocal of mean measured round-trip time per stream. Negotiation timing excludes dialing. No application payloads are logged.

One local x86-64 debug run with 2000 measured requests per stream on December 23, 2026 produced the following values.

| Transport | Bytes | P50 | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|
| TCP/Yamux | 64 | 366.9 | 471.4 | 536.4 | 715.8 |
| TCP/Yamux | 65536 | 495.5 | 553.6 | 723.5 | 955.6 |
| QUIC | 64 | 989.0 | 1339.4 | 1532.9 | 1912.7 |
| QUIC | 65536 | 979.8 | 1356.3 | 1588.0 | 2526.3 |

The Go QUIC stack reported a 416 KiB receive buffer against a requested 7168 KiB. This small loopback sample cannot establish production performance or performance on lossy links. Test optimized builds, repeat in alternating order and report host limits before selecting a deployment transport.

### Longer run and timeout regression

Running with ANP_ROUNDS=10000 exposed an unexpected EOF during QUIC. The Go fixture used one absolute ten-second deadline for the entire connection stream. It now sets a fresh ten-second deadline before reading each frame. An idle or stalled frame still times out. The outer Rust deadline remains 120 seconds per transport run. The Go regression test checks renewal against the framing vectors without sleeping.

After the fix all 40,000 measured echo exchanges completed and matched their requests. The following local debug sample uses the same units as above. The Go test build overlapped part of the run. Host contention and receive buffer limits make these diagnostics unsuitable for choosing a production default.

| Transport | Bytes | P50 | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|
| TCP/Yamux | 64 | 401.0 | 856.7 | 1621.5 | 4568.4 |
| TCP/Yamux | 65536 | 562.6 | 1000.2 | 2171.0 | 5071.4 |
| QUIC | 64 | 1711.7 | 5202.3 | 8993.0 | 14851.3 |
| QUIC | 65536 | 1887.6 | 6584.3 | 11295.1 | 18818.3 |

## Native architecture runs

The Transport load workflow builds the Rust client in release mode and the independent Go peer on separate x86-64 and ARM64 Linux runners. It verifies uname, prints compiler versions and writes results to the job summary. Run it manually or on changes to this lab. No Raspberry Pi, emulator, external service or storage benchmark is involved.

To reproduce on a Linux test host with iproute2, netem, unshare, runuser and permission to create network namespaces, build the two executables first. Run as a regular user with noninteractive sudo available for isolated network setup.

```sh
(cd interop/go && go build -mod=readonly -o /tmp/anp-peer .)
cargo build --locked --release --manifest-path p2p/Cargo.toml --example interop
bash tools/native-load.sh /tmp/anp-peer "${CARGO_TARGET_DIR:-p2p/target}/release/examples/interop"
```

Each run uses a fresh loopback-only network namespace. The second run adds a nominal 1 ms per direction and 0.05% random packet loss at the loopback interface. Inspect the reported drop counters. Each stream measures 2000 requests after warmup. Packet loss varies, and 2000 samples give a noisy P99.9. Treat this as a correctness and measurement exercise. Shared runner results do not establish hardware superiority or an enterprise latency SLO.

### Replay local model output alongside a file

Run `bash tools/interop.sh` at the repository root. Before the optional fixed-size load,
each transport replays the same 128 ASCII chunks from [counting.json](counting.json)
and transfers the 592,301-byte project PNG in 4 KiB frames on a second stream.
Both streams share one connection. Rust checks each Go echo byte for byte.
The native load workflow repeats this check under netem on both architectures.

The fixture comes from a fixed counting prompt on local Ollama with
`qwen2.5-coder:0.5b` (128 reported generation tokens). To inspect a fresh
capture, run `python3 interop/capture.py > /tmp/counting.json` with that model
installed. Generation may vary. CI uses the checked-in capture and requires
no inference server. Response chunks need not correspond one-to-one to tokens.
Replay runs as fast as the consumer permits and excludes inference latency.

Each flow has its own eight-frame queue. Queue time starts after a slot is
reserved and ends at dequeue. RTT starts there and ends after reading the
echo. Bytes per second count verified outbound payload over wall time per
flow, including backpressure. Values describe this fixture with one outstanding
echo per stream. They exclude producer wait for capacity from queue time.
At these small sample counts P99.9 equals the maximum. Use the larger
fixed-size run for tail comparisons. Logs contain aggregate timings and counts.
