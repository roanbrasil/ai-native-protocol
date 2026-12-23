# AI Native Protocol 0.2.0

## Changes

- [TLS session clients](sdk/README.md) for Python, TypeScript, Go and Java.
- [Federated discovery and service quotes](docs/federation.md) with optional
  counteroffers, per-offer budgets and durable acceptance receipts.
- [Verified libp2p discovery](p2p/README.md#verify-decentralized-capability-discovery)
  using Kademlia candidates and signed GossipSub notices.
- [Live Studio integration and checkpoint recovery](docs/sessions.md)
  and an [agent verification skill](skills/ai-native-protocol/SKILL.md).

## Upgrade from 0.1.0

Keep ai-native/0.1 and binary frame version 1. Existing fixed-price clients
can continue using list, quote and accept. Counteroffers require both ends
to support the extension. No model calls or payments occur during negotiation.

Stop the provider before backing up its SQLite database. Use SQLite's backup
API to include committed data. Upgrade one provider at a time and start with
floors disabled. Opening the provider database adds counter_rounds without
replacing quotes. Check existing receipts before enabling negotiation.
Before rolling back, stop new work, reconcile accepted requests, and wait for
outstanding quotes to expire. Preserve the current database and receipts.
Restoring an older backup alone can lose later acceptances.

## Validation and limits

Run tools/conformance.sh for core, evidence, p2p, combined and browser, then
run tools/sdk-check.sh. Set AIDE_LIVE_MODULE to test the compiled Studio
handler with a simulated model. Use tools/check-remote.sh for a separate
two-host check. P2P identity and the mTLS service directory remain separate.
DIAL compatibility, live model execution and physical host failover have
not been certified.
