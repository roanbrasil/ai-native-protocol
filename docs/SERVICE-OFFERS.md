# Asynchronous service offers

The experimental negotiation module models one authorized fixed-price offer on a host. It adds no binding or wire protocol. Run this example from the repository root.

```sh
cargo run --locked --example negotiation
cargo test --locked --test round
```

The [sample](../examples/offer.json) follows the offer fields of the AyniMesh review fixture. Each host may supply its own equivalent JSON. Keep request IDs unique across changes to the contract, price, provider, policy or capability. Validate residency, contract and authorization before creating a round. A successful lookup does not authorize execution.

| Actor and input | State | Commitment in US cents |
|---|---|---:|
| Buyer accepts a 5 cent quote under a 10 cent limit | Accepted | 5 |
| Buyer asks to stop | CancellationRequested | 5 |
| Provider confirms cancellation | Cancelled | 0 |
| Alternatively, provider completes before confirming cancellation | Completed | 5 |

The host binds actor to the authenticated principal. Stamp events with authoritative Unix seconds and a consecutive sequence starting at one. An offer expires at the specified second, checked lazily on a buyer command. An accepted job can finish after expiry. A timeout alone never releases a commitment. Exact duplicates return false. A changed event at the same sequence conflicts. True means a transition was recorded, including expiry. Only dispatch on a new transition into Accepted.

Persist the immutable offer, buyer, limit and ordered events together. Replay into a fresh Round with the same inputs before admitting new work. Replay must never dispatch jobs. A production host needs atomic budget reservations across rounds, durable deduplication and a transactional outbox. This in-memory model provides none of those guarantees and performs no payment.

An orchestrator could use AyniMesh for candidate selection, AIDE for approval and Sinew for execution. The example requires none of them. MCP and A2A decision payloads in this repository carry reports. Do not interpret such reports as acceptance commands. A DIAL mapping awaits the original specification and license review.
