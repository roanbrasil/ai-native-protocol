# AI Native Protocol over libp2p

This experimental Rust library runs independently of the CLI. No broker,
external registry or model provider is required. The library pins the
pre-release libp2p-stream adapter. Keep the lockfile for reproducible tests.

## Local check

From the repository root, run the following commands with Rust and Cargo.

```sh
cargo test --locked
cargo test --manifest-path p2p/Cargo.toml --locked
```

[The integration test](tests/transport.rs) is a runnable two-peer example.
It opens ephemeral loopback ports, negotiates two concurrent streams, sends
a split decision and verifies that it still needs review. An unsupported
protocol fails independently. The second channel can close while the first
continues to exchange bytes.

## Connection lifecycle

```mermaid
flowchart TD
  Host[Tokio application] --> Swarm[libp2p Swarm]
  Swarm --> QUIC[QUIC v1 with native streams]
  Swarm --> TCP[TCP with Noise and Yamux]
  QUIC --> Select[Multistream-select per stream]
  TCP --> Select
  Select --> Caps[Capability document]
  Select --> Decision[Decision binding]
  Select --> Custom[Application protocol]
  Swarm -. optional .-> Gossip[Signed GossipSub notices]
  Swarm -. optional .-> DHT[Kademlia memory store]
```

1. Call `build(key, Options::default())` with the local identity. Use a
   persistent key for a stable PeerId. Select the transport by dialing a
   multiaddress ending in `/tcp/PORT/p2p/PEER_ID` or
   `/udp/PORT/quic-v1/p2p/PEER_ID`. QUIC here carries libp2p directly.
2. Register `Control::accept` before opening a channel. Keep the returned
   stream receiver alive and poll the swarm continuously. Process application
   work in separate tasks with bounded concurrency and deadlines. Check
   the authenticated peer against the application's permissions per protocol.
3. Open `/ai-native/capabilities/0.1` and send the receiver's
   `Profile::describe()` JSON. Use `select_peer` and `pack_for` to select
   the binding. The example handles one decision per exchange.
4. Send the selected binding name and the resulting wire bytes as two frames over `/ai-native/decision/0.1` and validate
   them with `unpack`. Frame each record using a four-byte big-endian length
   followed by at most 65,536 bytes. Discard the stream after an interrupted
   frame. The profile's smaller payload limit still applies. Other protocol
   IDs may define their own framing.

Gossip and discovery default to off. Enabling them installs signed GossipSub
and an in-memory Kademlia behaviour. Applications choose topics, seed peers
and DHT mode. The test uses a known seed. Production deployment would also
require authorization, resource limits, operational monitoring and testing
outside loopback. The transport provides no persistent delivery receipts,
replay, consensus, semantic search or HTTP/3 browser transport.

## Locate providers by profile and operation

Use `capability::capability_key("ayllu/aap/0.1", "debate.decision")` for
an exact lookup. Each component uses its original UTF-8 bytes with a one-byte
length, following the prefix `/ai-native/capability/0.1/`. No normalization,
translation or approximate matching occurs. Both fields must be nonblank,
contain no control characters and fit in 255 bytes. Keys reveal their contents
to participants, so use public identifiers only.

Enable discovery, add a known seed to Kademlia and poll the swarm. The provider
calls `start_providing(key.clone())`. After publication the requester calls
`get_providers(key)` and collects matching query events. Treat the returned
peer IDs as candidates. Verify permission and negotiate the current capability
document before sending decisions. Calling `stop_providing` stops republication.
Remote records may persist until expiry.

The `discover_provider_through_a_seed` test connects three independent
loopback swarms. Only the seed address is provided to the requester.

## Two terminals

From the repository root build the example and start a one-shot receiver.

```sh
cargo build --locked --manifest-path p2p/Cargo.toml --example exchange
bin="${CARGO_TARGET_DIR:-p2p/target}/debug/examples/exchange"
"$bin" receive quic > received.json
```

Copy the complete multiaddress printed on stderr, including the final peer ID.
In a second terminal in the repository root, paste the address when prompted.

```sh
bin="${CARGO_TARGET_DIR:-p2p/target}/debug/examples/exchange"
read -r address
"$bin" send "$address" < examples/split.json
```

Inspect `received.json` after the receiver exits. Expect `needs_review`, a
null winner and both ballots. Repeat with `receive tcp` and a fresh address
to exercise Noise and Yamux. The script below automates both runs.

```sh
python3 p2p/examples/check_exchange.py "$bin"
```

### Exchange contract

The receiver sends one capabilities frame. The sender chooses a binding from
the advertised list and opens a decision stream. It sends the UTF-8 binding
name and the packed document in separate frames. The receiver requires the
same PeerId on both streams, validates the document, writes the payload to
stdout and replies with `validated`. The sender returns `done` before
disconnect. Validation confirms application parsing and output only. An
interrupted exchange can have an unknown outcome. Reconcile any external
effects before retrying.

The demo binds IPv4 loopback only and accepts the first local peer. Use a
trusted workstation and synthetic data. The sender pins the advertised peer
ID, but the receiver does not maintain an allowlist. The network exchange
has a 90-second deadline. Supply a finite stdin file. Use a fresh receiver
for each exchange. No deployment, durable ACK or automatic retry is implied.

Set ANP_EXCHANGE_TIMEOUT_MS to override the example network deadline in milliseconds. The CLI reads finite stdin synchronously. Run `bash tools/conformance.sh p2p` from the repository root to exercise both transports, malformed JSON, a mismatched peer ID and an idle receiver timeout. See [receipt semantics](../evidence/README.md#reconnect-contract-for-host-implementations) before retrying a request.

## Custom SDK example

Run `cargo test --locked --manifest-path p2p/Cargo.toml --test transport one_` to open a third-party job status protocol while the capability and decision streams remain live. Both peers run locally. See [exchange](tests/transport.rs) for the runnable code.

1. Choose a namespaced versioned protocol such as `/example.org/job-status/1`. Register it once with `incoming.accept(STATUS)` before dialing.
2. Poll both swarms while the caller awaits `control.open_stream(peer, STATUS)`. Authorize the peer returned by the incoming stream for this specific protocol. The example compares it with the expected test peer.
3. Use write_frame and read_frame for a request and response. The example sends job-42 and receives pending. Drop a cancelled stream and keep the other negotiated channels open.

MCP and A2A bindings encode the decision payload. Native MCP sessions and A2A task lifecycles need host adapters. DIAL has no negotiated binding here. Reserve a separate stream ID after agreeing its version and lifecycle. Kafka and Chaski payload checks run with `bash tools/conformance.sh core` without broker clients or servers.

## Independent checkpoint witnesses

With the evidence feature, [witness](src/witness.rs) uses two pinned libp2p identities. Both must sign identical thread, epoch, previous root, current root and count. The verifier requires consecutive epochs and nondecreasing counts. Persist the last accepted statement atomically before using it, including across restart. Check the statement against your local journal. If a witness is offline, retain the last checkpoint and flag pending evidence. Investigate divergent statements before accepting another epoch.

Run `cargo test --locked --manifest-path p2p/Cargo.toml --features evidence synthetic_fork`. The synthetic test exercises stale, repeated-signer and conflicting-root cases. This model cannot prove set inclusion across epochs, detect collusion or establish wall-clock freshness. An external anchor could publish a commitment to the accepted statement for later comparison, at the cost of public timing, finality delays and a chain dependency. Defer anchoring until a deployment requires public verification. No production wallets or ledger calls are used.

## Per-protocol authorization

For an application with a persistent identity, load the libp2p protobuf key from your own secret manager with access::restore, clear the source buffer and pass the resulting key to build. Fail startup on missing or invalid material. The CLI remains ephemeral.

Start with access::Policy::default() and call replace with trusted (PeerId, StreamProtocol) pairs. Share clones of the same policy across handlers. Pass the authenticated incoming peer and the actual negotiated protocol to authorize. Check the grant before each frame, again after awaits and immediately before side effects. Close on denial. See the job-status stream in tests/transport.rs for a live connection example.

Replacement invalidates every existing grant. Reloading the same list also requires fresh authorization. For rotation, install the new peer ID, switch clients and remove the old ID. For emergency revocation, replace immediately, cancel handlers and disconnect the old peer. Grants cannot retract bytes already sent or cancel a blocking host operation. Raw swarm access requires the host to apply this policy on each path.

Audit policy revision, protocol, time, decision and a local opaque peer alias. Exclude decision bytes, raw identities, private material and network addresses. Restrict access to the separate alias mapping.

## Discovery and overload

The default builder leaves mDNS off. Use build_with_lan with an explicit true only on a trusted multicast network. It may advertise addresses on multiple interfaces. Enforce interface boundaries in the host network namespace. Handle LAN discovery and expiry events as hints. Never grant access based on discovery.

GossipSub uses signed messages with the pinned library's default protocol negotiation, including /meshsub/1.1.0. The topic /ai-native/notices/0.1 carries an eight-byte big-endian Unix expiry in seconds and a capability_key. Only feed strict verified messages from authorized publishers to Notices. It accepts up to 1024 live issuer/key pairs with a maximum remaining lifetime of 60 seconds. Duplicate or older expiries are ignored. Keep clocks synchronized. Notices are ephemeral.

Publish the same exact key to Kademlia. After a provider lookup, check local trust, call live_offer with a finite deadline and pass the returned document to Profile::select_peer before packing a decision. Removing an advertisement stops renewal. Stale cached providers can remain. Withdraw the live handler too. Ignore timed out or incompatible offers. See discover_provider_through_a_seed in tests/transport.rs.

The swarm limits established connections to 128 overall and two per peer, with 32 pending in each direction. Share one Admission instance per application. Reserve maximum outstanding buffer bytes before spawning each stream task, keep its permit until buffers drop and reject WouldBlock without queuing. Apply a deadline to the entire task and drop its stream on cancellation. Allocate lanes by trusted protocol policy.

| Lane | Streams per peer | Total reservation |
|---|---:|---:|
| Control | 4 | 1 MiB |
| Tokens | 8 | 4 MiB |
| Bulk | 2 | 16 MiB |

Separate reservations preserve control capacity under bulk pressure. They do not guarantee FIFO service within a lane or bound transport internals, decoded object memory or host code bypassing admission. Each wire frame remains capped at 64 KiB.

## Ranking authorized providers

Use capability_key for exact discovery. Resolve localized intent through a host-reviewed Ontology alias map. After live validation and authorization, pass only compatible candidates to Ontology::rank. Each must match the ontology revision, operation, region, cost ceiling in millionths of the same currency and latency ceiling in milliseconds. Without a request vector, prefer lower cost and latency, then PeerId. With a vector, first prefer higher cosine similarity within an identical embedding space. Use immutable model, tokenizer and preprocessing revisions in the space ID. Invalid dimensions, zero norms, non-finite vectors and mismatches abstain.

Run `cargo test --locked --manifest-path p2p/Cargo.toml --test ranking`. The English, French and Portuguese fixtures supply three explicit aliases, two eligible peers and two synthetic vector spaces. In the initial ranking both expected providers are returned in each language (6 of 6 expected, 6 returned, precision and recall 1.0). Unknown intents return no peers. Switching the request to v2 excludes both v1 peers until a matching offer arrives. Production hosts should populate a parallel v2 index and compare decisions before switching. These fixtures measure deterministic filter behavior only. No model or tokenizer is invoked, so inference token use inside the test is zero. Measure external embedding generation separately before estimating savings.

## Admission telemetry

Share one Admission across handlers. Read `snapshot(lane)` for a consistent per-lane snapshot or append `prometheus()?` to your protected metrics endpoint. No listener is started. Only the fixed lane labels control, tokens and bulk are exposed. Do not add peer IDs, prompt text or request IDs as metric labels.

The instance caps active permits at 512 control, 1024 token and 256 bulk reservations. Each limit equals the per-peer stream allowance multiplied by the default 128 connection ceiling. Both the byte and permit limits apply. Hold one permit per active stream through cancellation and buffer release.

- active and reserved_bytes are current permit gauges. They exclude transport and allocator overhead.
- accepted_total and invalid_total count admitted and malformed requests.
- peer_limited_total, stream_limited_total and byte_limited_total count valid rejected requests. The first matching reason wins in that order.
- lock_wait_nanoseconds_total and max_lock_wait_nanoseconds measure elapsed time to acquire the reservation mutex. The API rejects immediately on exhaustion. It has no pending application queue.

For example, `sum by (lane) (rate(anp_admission_byte_limited_total[5m]))` estimates byte-budget rejections per second. Compare against accepted_total before adjusting reservations. A high peer_limited_total can be caused by one busy peer, even with unused global capacity.

### Select the exchange profile

For the loopback exchange example use `exchange --profile live receive quic`
and `exchange --profile live send MULTIADDR < examples/live.json` in separate
terminals from the repository root. Substitute offer and examples/offer.json
to carry a service proposal. Both sides must choose the same profile.
Omitting the flag keeps the existing decision stream. The example pins
the peer and validates the payload before replying. Run
`bash tools/conformance.sh p2p` to exercise all six profile/transport pairs.

## Native multiplexing and semantic suggestions

[Binary streams](../docs/binary.md) negotiate a compact envelope and
optional compression independently on three concurrent substreams.

Ontology::discover resolves exact aliases first. For an unknown intent
it compares a query vector to trusted local concepts, groups aliases
by operation and requires a minimum cosine score and a margin over the
second operation. Mixed revisions, invalid vectors or tied best scores
abstain. It only ranks already authorized offers for the selected operation
using the existing region, latency, cost and embedding-space checks.
The result is advisory. Confirm the authenticated peer's live capabilities
and permissions before dispatch.

Run the optional multilingual example with a local Ollama instance and
bge-m3 installed. The script sends three fixed strings to loopback only.

```sh
python3 p2p/examples/embed.py | cargo run --locked --manifest-path p2p/Cargo.toml --example discover
```

One local batch using bge-m3:latest (790764642607) mapped a Portuguese
code review query to code.review with cosine 0.7027, ahead of translation
at 0.4735. The example uses 0.60 minimum and 0.10 margin, two synthetic
provider entries and one shared embedding batch. This is a functional
example. Calibrate on labeled requests and pin immutable revisions before
using persistent indexes. Exact alias ranking remains available offline.

## Verify decentralized capability discovery

Use capability::ProviderRegistry with a local Profile and up to 1024
authorized peer IDs. The application owns the swarm and polls it while
verification runs. The registry is in memory and scoped to one profile.

1. Use registry.key() for Kademlia start_providing and get_providers.
   Match the active query ID before passing FoundProviders to candidates.
2. Feed messages from strict signed GossipSub on capability::TOPIC to
   observe with Unix seconds. An authorized fresh notice invalidates the
   old session and returns a candidate. Duplicate notices are ignored.
3. Call refresh with a channel control, candidate ID and timeout. The
   provider must answer CAPABILITIES with its current profile document.
   The previous lease is removed before the probe. Incompatible replies
   or timeouts leave the provider unavailable.
4. Obtain session immediately before use. The lease lasts 30 seconds.
   Drop borrowed sessions promptly. Call disconnected on transport loss
   and revoke on policy removal. Neither discovery mechanism grants tool
   execution permissions.

Run `cargo test --locked --manifest-path p2p/Cargo.toml --test transport`
for signed notices and the three-node seed, provider and client scenario.
These tests use loopback. The Rust registry and the Python mTLS price
directory have independent identities and wire contracts.
