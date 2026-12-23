<img src="assets/ai-native-protocol.png" width="112" alt="AI Native Protocol">

# AI Native Protocol

[Version 0.2.0 changes and upgrade guide](CHANGELOG.md)

Carry decisions, live agent runs and service offers across tool results, agent messages and event streams. The Rust CLI validates both sides of each conversion.

[AI Native Protocol specification](SPEC.md) · [Research and related protocols](docs/RESEARCH.md) · [Example profile](aap.json)

## Start with the common interface

[Decentralized provider verification](p2p/README.md#verify-decentralized-capability-discovery) · [Restart recovery](docs/sessions.md#recover-live-progress-after-a-restart)

[Discover providers and negotiate service quotes](docs/federation.md)

[Connect two agents, use Agent Live Studio and automate checks with the Codex skill](docs/sessions.md).

Try [binary framing and simultaneous streams](docs/binary.md), [Python, TypeScript, Go and Java SDKs](sdk/README.md) and [semantic capability suggestions](p2p/README.md#native-multiplexing-and-semantic-suggestions).

Run `cargo run --locked -- catalog` to list installed profiles. Use [the unified interface](docs/unified.md) to exchange an AIDE snapshot, stream offers through one process and benchmark session reuse.

## Try a split vote

With Rust and Cargo installed, run these commands from the repository root.

```sh
cargo build --locked
bin=target/debug/ai-native-protocol
"$bin" pack mcp@2025-11-25 < examples/split.json |
  "$bin" bridge mcp@2025-11-25 a2a@1.0 |
  "$bin" unpack a2a@1.0
```

The two participants voted for different proposals. The output keeps `status` at `needs_review`, `winner` at `null` and `verified` at `false`. Change the sample status to `consensus` and the validator rejects it.

The CLI works locally. It supports an MCP tool result, an A2A data part, a Kafka record value and a Chaski event payload. The host application handles network sessions and delivery.

## Optional peer transport

The [experimental Rust P2P library](p2p/README.md) carries all three profiles over multiplexed QUIC or TCP with Noise and Yamux. It has a separate Cargo manifest and leaves the CLI dependency set unchanged.

### Run two local peers

Build the optional exchange example from this directory. The Python check
starts separate receiver and sender processes over QUIC and TCP, compares
the entire received decision with the input and exits. No broker is needed.

```sh
cargo build --locked --manifest-path p2p/Cargo.toml --example exchange
python3 p2p/examples/check_exchange.py "${CARGO_TARGET_DIR:-p2p/target}/debug/examples/exchange"
```

For manual execution see [two terminals](p2p/README.md#two-terminals).
This loopback example uses ephemeral identities. Only run it with sample data
on a trusted machine. [Roadmap and acceptance criteria](docs/ROADMAP.md).

## Compatibility

Read the [specification](SPEC.md) and the [decision profile](aap.json). The release version is 0.2.0. The wire identifier stays `ai-native/0.1` for compatibility.

To let the receiver choose the representation, follow the [capability exchange example](SPEC.md#8-local-capability-discovery).

## Run the checks

Run `cargo test --locked` for the Rust suite. For the optional MCP SDK check, build the CLI first and run the following commands.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install mcp==1.28.1
.venv/bin/python check_bridge.py
```

[Releases](https://github.com/roanbrasil/ai-native-protocol/releases) · [Tags](https://github.com/roanbrasil/ai-native-protocol/tags)

[<img src="assets/logo-192.webp" width="34" alt="daath.ai"> Developed by daath.ai](https://daath.ai)

## Offline evidence and reconnects

[Run the evidence tutorial](evidence/README.md) to merge independent AAP decisions, verify a Merkle proof, reproduce a raw IPFS CID and synchronize missing events over QUIC or TCP/Yamux. The optional module is experimental. See [design decisions and research](docs/DISTRIBUTED-EVIDENCE.md) and the [issue roadmap](docs/ROADMAP.md).

For [negotiation vectors](examples/negotiation.json), overlay each patch on a fresh CLI describe result. Run pack-for with [the split vote](examples/split.json). Expect the indicated error or unpack with the single offered binding and compare the full JSON value. Run `bash tools/conformance.sh core` to reproduce.

For local AMD64 and ARM64 images of the stateless CLI and Kubernetes Job examples, see the [operator guide](deploy/README.md).

[Run the Rust–Go interoperability check and concurrent model output and file benchmark](interop/README.md).

[Run the asynchronous service offer example](docs/SERVICE-OFFERS.md) to replay a fixed-price acceptance and cancellation.

[Connect across private networks](p2p/RELAY.md) with the optional Circuit Relay v2 client and run the isolated bridge and dual-NAT labs.

[Try browser-to-Rust WebTransport over HTTP/3](browser/README.md) with Chrome and a local ephemeral certificate.

### Agent Live Studio interoperability

Validate a run exported by AIDE or another orchestrator with
`cargo run --locked -- inspect-run < examples/live.json`. The optional
[run snapshot](docs/live.md) supports progress, tool activity, approval
checkpoints, failures and cancellation. It requires no Studio installation.

### Compact streams and scheduling

[Try MessagePack, LZ4, Zstandard and weighted scheduling](docs/compact.md). Compare queue delay and per-record validation latency over QUIC and TCP/Yamux. The optional Rust feature keeps existing JSON and binary v1 defaults.
