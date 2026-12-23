# Offline AAP evidence

Run these commands from the repository root with Rust stable and Python 3.

```sh
cargo run --locked --manifest-path evidence/Cargo.toml --example offline > /tmp/anp-block.json
python3 evidence/examples/check_block.py /tmp/anp-block.json
# Optional, with the ipfs executable on PATH
python3 evidence/examples/check_block.py /tmp/anp-block.json --kubo
bash tools/conformance.sh combined
```

The example writes one exact block to stdout. Preserve whitespace, including the absence of a trailing newline. The expected raw CIDv1 is
`bafkreiheg5mqepmmmap5cokiz62n4qfuwsnjxs5hucageqa3ct4thu3jr4`.
The Python check independently computes the identifier. The optional check uses an isolated offline Kubo repository. No provider or pinning service is needed. A CID alone supplies neither retention nor confidentiality. Keep sensitive decisions off public networks. See [IPFS privacy](https://docs.ipfs.tech/concepts/privacy-and-encryption/).

## What replicas agree on

Each Journal holds one thread. Start with clock 1 and append using one plus the maximum parent clock. Keep concurrent heads even when their votes conflict. A higher clock alone cannot demonstrate causality. Merge stages the union and commits only after validation. Convergence requires all events to arrive and the union to fit within 4096 events and 8 MiB. The host must retain the journal across restart and handle quota exhaustion.

The ID is SHA-256 of compact serde_json bytes in struct order (actor, clock, parents, decision). Parent IDs are sorted 32-byte arrays. Decision is a string containing the original report. JSON reformatting can change identity. Raw CIDv1 uses codec 0x55 and SHA2-256 multihash 0x12. Sort IDs lexicographically and hash each binary ID prefixed by ASCII `ai-native/0.1/ayllu/aap/0.1/evidence/leaf/`. Use rs_merkle 1.5 SHA-256 pair hashing and promote an unmatched node. Verify membership with an independently trusted root and count. Sorted insertion can change old indices. This provides no append-only consistency proof. Actors are self-asserted.

## Synchronizing

Enable the p2p crate's evidence feature. See [the transport test](../p2p/tests/transport.rs). Authenticate and authorize the peer for this thread before serving. Use a host deadline and reset the stream on failure.

1. Negotiate `/ai-native/evidence/0.1`. Pair pull with serve. The requester sends one frame containing byte 1 followed by zero or more binary head IDs.
2. The sender subtracts the ancestor closure and sends a framed four-byte big-endian total followed by framed chunks of 65536 bytes except the last. Each frame starts with its big-endian u32 length. Unknown heads or a head list too large for one frame trigger a bounded full snapshot. Equal histories return `[]`.
3. Reverse roles for the other direction. Check both checkpoints. A truncated response leaves the receiver unchanged. Each pull costs one request and at most 8 MiB of response payload. Rate limits across requests belong to the host.

## Packet lifecycle

The in-memory packet model borrows terminology from [IBC](https://ibcprotocol.dev/how-ibc-works). Validate the application message first. Scope positive sequences by sender, receiver and channel. Dispatch only when accept returns true. A duplicate with different content conflicts. Timeout leaves the outcome unknown. A matching late acknowledgement may complete the operation. Transport completion alone says nothing about execution. The model has no crash persistence, authenticated chain state, light client, proof verification or on-chain timeout. Production users need a durable inbox and transactional coordination with effects before retrying.

### Reconnect contract for host implementations

A completed write only transfers bytes. The example CLI's validated response confirms validation and a stdout flush. A durable application ACK requires a separate authenticated receipt after the host commits the effects and receipt together.

Persist a fresh channel epoch and increasing sequence before the first attempt. Keep the same sender, receiver, epoch, sequence and exact body digest across retries. Never reuse an epoch after losing its sequence counter. For idempotent hosts, try at most three reconnects with jitter within 250 ms, 500 ms and 1 s respectively, bounded by the caller deadline. Reauthenticate on reconnect. First query the stored receipt. Return the prior result if committed, wait if pending and resend only if absence is authoritative. Stop on a conflict, revoked access or expired deadline. Preserve unknown outcomes for reconciliation. Without a durable host inbox do not automatically retry side effects. The library models these transitions in memory and does not schedule retries.
