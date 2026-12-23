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
