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
4. Send the resulting wire bytes over `/ai-native/decision/0.1` and validate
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
