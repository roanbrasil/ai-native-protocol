# Distributed evidence decisions for 0.2.0

This is a focused engineering review. It does not establish novelty. The [tutorial](../evidence/README.md) identifies the implemented subset.

## Published research

- [Lamport, CACM 1978](https://lamport.azurewebsites.net/pubs/time-clocks.pdf) motivates the parent clock. Two offline reviewers can both produce clock 2. Keep both votes.
- [Shapiro et al., SSS 2011](https://cbaquero.github.io/web/papers/conflict-free-replicated-data-types/) and [Gomes et al., OOPSLA 2017](https://doi.org/10.1145/3133933) motivate idempotent set union and permutation tests. A converged set can contain contradictory decisions. Selecting a single authoritative outcome requires an additional policy or agreement protocol such as [Paxos](https://doi.org/10.1145/279227.279229).
- [Trautwein et al., SIGCOMM 2022](https://tysong.github.io/files/IPFS22.pdf) study IPFS. Evaluate provider discovery separately from local content verification. Our offline Kubo round trip measures the latter only.
- [IA-CCF, NSDI 2022](https://www.usenix.org/conference/nsdi22/presentation/shamis) and [CONIKS, USENIX Security 2015](https://www.usenix.org/conference/usenixsecurity15/technical-sessions/presentation/melara) motivate independent verification. A storage provider retains bytes, an actor asserts a decision and a witness attests to a checkpoint. Future signed checkpoints should bind thread, epoch, root, count and previous checkpoint. Persist the last accepted epoch, reject stale checkpoints, compare independent witnesses and quarantine conflicting roots for the same epoch. Before considering a ledger, test synthetic forks, witness outages and finality delays. No ledger integration or external transactions in this release.

## Decision 22 — private admission

[Chaum's blind signatures, CRYPTO 82](https://chaum.com/publications/) motivate separating issuance from redemption. [RFC 9474](https://www.rfc-editor.org/rfc/rfc9474.html) and [Privacy Pass architecture](https://www.rfc-editor.org/rfc/rfc9576.html) are technical references. A future issuer checks entitlement, a client obtains a token through an established implementation, and a verifier checks context, expiry and single redemption. Blind issuance does not encrypt a decision. Peer IDs, timing, addresses and rare capabilities can still link requests.

Keep authenticated identities for accountable services with immediate per-agent revocation. Limit a future private trial to low-risk discovery with issuer-side quotas and short-lived tokens. Require interoperable library test vectors, concurrent redemption tests, key rotation, verifier restart tests and metadata review before enabling it. There is no anonymous admission mode today.

## Decision 24 — metered services

[Sprites and State Channels, FC 2019](https://dblp.org/rec/conf/fc/0001BBKM19.html) informs the distinction between bilateral economic commitments and multiplexed byte streams. For ordinary inference, retain a receipt per operation with the model revision, input and output counts, price schedule and accepted total. A disputed meter still requires evidence of usage.

Consider a channel only for repeated paid calls across mutually distrustful operators. Both sign increasing cumulative updates within a funded cap and retain the newest mutually accepted state. Stop service at the cap or on disagreement. A settlement system must support opening, finalization and a challenge window with an available watcher. Compare opening, closing, dispute and locked-capital costs per completed call against ordinary invoicing. Offline agents unable to monitor disputes should use ordinary billing. No wallet, collateral or payment dependency belongs in the core.

## Scope of evidence

[IBC packet semantics](https://ibcprotocol.dev/how-ibc-works) are a protocol reference. [Merkle-CRDTs](https://arxiv.org/abs/2004.00107) is treated here as a preprint. Neither is counted as peer-reviewed validation of this implementation.
