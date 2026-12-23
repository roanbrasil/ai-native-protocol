# AI Native Protocol 0.1.0

Experimental specification · Parent identifier `ai-native/0.1`

A developer needs to carry a team decision from a tool result to an agent and an event stream. The vote must keep the same meaning through each conversion. The application supplies a decision and a list of formats the recipient accepts. The bridge selects a compatible format and checks the decision before and after conversion.

This draft covers reports only. It grants no permission to execute a task, pay a contractor or approve a change. It defines no network service.

## Try it

Run from the repository root with Rust installed. The optional Python check uses the MCP SDK.

```sh
cargo build --locked
bin=target/debug/ai-native-protocol
"$bin" pack mcp@2025-11-25 < examples/split.json |
  "$bin" bridge mcp@2025-11-25 a2a@1.0 |
  "$bin" unpack a2a@1.0
cargo test --locked

```

The result contains the original split vote. Status remains `needs_review` and verified remains false. Use another decision in the same format to process a different vote.

## 1. Roles and scope

| Role | Responsibility |
| --- | --- |
| Parent | Defines the envelope, compatibility rules and report-only semantics |
| Child profile | Names an operation and adds limits, required capabilities and domain validation |
| Adapter | Checks the native record and returns its thread identifier |
| Binding | Maps the envelope into a particular application data format |
| Host | Discovers peers, authenticates them, authorizes access and handles delivery and retries |

The first child is [AAP 0.1](aap.json). Its standalone JSON remains valid without this layer. MCP and A2A retain their own specifications. Kafka and Chaski carry data. A binding here covers only the indicated part of each system.

## 2. Parent and child compatibility

A host MUST register a local adapter and load a [profile manifest](aap.json) before processing input. A manifest contains no executable code. It MUST carry exactly these six fields.

| Field | Requirement |
| --- | --- |
| parent | Exact supported parent identifier |
| profile | Nonempty versioned child identifier matching the adapter |
| operation | Nonempty operation matching the adapter |
| max_bytes | Positive integer up to the smaller of 65,536 and the adapter limit |
| requires | Ordered list of additional capabilities matching the installed adapter |
| bindings | Nonempty subset of the binding identifiers in section 4 |

The effective requirements are `thread` and `report-only`, followed by the child requirements in order, dropping duplicates after their first occurrence. A child cannot remove inherited requirements. AAP adds `aap.tally`, limits the native decision to 16,384 bytes and uses the [standalone tally validator](src/decision.rs).

A host MUST reject an unknown parent, unsupported profile, missing capability or unsupported mandatory field. Versions match exactly. A new parent revision requires an explicit mapping, updated tests and a manifest targeting that revision. A host MUST NOT silently relabel an older message. Migration can fail when the target cannot preserve the source semantics.

### Decision profile

The included [sample](examples/split.json) describes a two-way split. A decision carries the exact protocol AAP, version 0.1, kind debate.decision, a nonblank thread, an ordered ballots array, status and verified set to false. The only other permitted field is winner.

Use labels A and B for two participants or A, B and C for three. Each participant has a nonblank agent and model string. The pair must be unique. Each vote selects a label, says ABSTAIN or is absent or null. Only unanimous selection of a label permits consensus and requires that label as winner. All other valid outcomes require needs_review with winner absent or null. The tally cannot establish voter identity or the correctness of a proposal.

## 3. Selection and adaptation

1. Obtain an ordered list of acceptable bindings and the recipient's supported capabilities from the host. The Rust library exposes `Profile::negotiate`. The CLI assumes local capabilities and uses the supplied comma-separated order. It does not probe remote peers.
2. Reject the operation if any effective requirement is missing. Select the first offered binding present in the child manifest. Reject an empty intersection.
3. Check the native size and validate the child payload. Extract its nonblank thread. Reject invalid input before converting it.
4. Wrap it in the parent envelope. Validate the output again under the selected binding.
5. On receipt, check the expected binding, envelope and child. Reject mismatched thread identifiers. When bridging, decode the source first and repeat selection and validation for the target. No lossy fallback is permitted.

The JSON envelope contains exactly the following fields. Object key order has no meaning. The example shows the contents of an A2A data part.

```json
{
  "data": {
    "parent": "ai-native/0.1",
    "profile": "ayllu/aap/0.1",
    "operation": "debate.decision",
    "binding": "a2a@1.0",
    "requires": ["thread", "report-only", "aap.tally"],
    "thread": "discussion-42",
    "data": {
      "protocol": "AAP", "version": "0.1", "kind": "debate.decision",
      "thread": "discussion-42",
      "ballots": [
        {"label":"A","agent":"local","model":"alpha","vote":"B"},
        {"label":"B","agent":"local","model":"beta","vote":"A"}
      ],
      "status": "needs_review", "winner": null, "verified": false
    }
  }
}
```

## 4. Binding rules

Every record is UTF-8 JSON of at most 65,536 bytes including its wrapper. Serializers MAY change whitespace and object key order. Applications that require byte identity must use another profile.

| Identifier | Exact output of this adapter |
| --- | --- |
| `mcp@2025-11-25` | [Tool result](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) containing structuredContent and a single text content item. The text duplicates the envelope using the Rust encoder's compact sorted JSON. Conflicting copies fail. |
| `a2a@1.0` | [A2A Part](https://a2a-protocol.org/latest/specification/) with the envelope in data |
| `kafka-value@1` | Envelope serialized as the record value |
| `chaski-payload@1` | Envelope object for the event payload |

The last two version numbers refer to these application mappings. The host supplies topic, partition, event ID, stream and other delivery metadata. The CLI does not publish messages. The MCP and A2A mappings are deliberately narrow subsets. Other valid protocol messages can fall outside them.

## 5. Failure and conformance

The CLI returns one record on stdout on success. Errors return a nonzero status and a diagnostic on stderr. Typical categories include unsupported_parent, unsupported_profile, missing_capability, no_common_binding, envelope_mismatch, conflicting_content, invalid_decision and thread_mismatch. No failure authorizes execution.

To add a child, implement a local validator returning the thread, declare its profile in a manifest, and load it through `Profile::load`. Test every supported binding in both directions, a missing parent capability, a mismatched version and an invalid native payload. The independent example child in [the Rust tests](src/lib.rs) demonstrates this without importing AAP rules into its validator.

## 6. Related work and design decisions

- [Agent Network Protocol's meta-protocol](https://github.com/agent-network-protocol/AgentNetworkProtocol/blob/main/06-anp-agent-communication-meta-protocol-specification.md) describes selection among protocols and profiles. This project uses the identifier ai-native to avoid overloading ANP.
- [AI Agent Interoperable Protocol Framework](https://datatracker.ietf.org/doc/html/draft-zahed-agent-comm-framework-01) is an Internet-Draft discussing a layered suite. Its publication as a draft does not imply IETF endorsement.
- [A survey of agent interoperability protocols](https://arxiv.org/abs/2505.02279) compares MCP, ACP, A2A and ANP. It provides context for their different responsibilities.
- [IBM ContextForge](https://github.com/IBM/mcp-context-forge) illustrates gateway and registry integration. This experiment is narrower. It tests whether a portable decision survives a change of representation and still satisfies its parent and domain rules.

This is a project draft. It makes no claim of novelty, external adoption or full conformance to any third-party protocol.

## 7. Implementer checklist for AI Native Protocol 0.1.0

The software release is 0.1.0. The parent wire identifier remains `ai-native/0.1`. An implementation claiming support for the AAP profile MUST use the exact identifiers in [aap.json](aap.json). A new software patch does not change the wire version by itself.

| Input or condition | Required behavior |
| --- | --- |
| Sender offers an unknown binding followed by a supported one | Pick the first compatible offer after capability checks |
| Either inherited capability is absent | Refuse negotiation, even if the child validator is installed |
| Version is unknown or the adapter and manifest disagree | Reject before conversion |
| Child thread differs from envelope thread | Reject on receipt |
| A split vote claims consensus | Reject before emitting a record |
| A valid disagreement passes through all four formats | Preserve the decision, including null winner and false verification |
| Text representation conflicts with MCP structured content | Reject the entire result |

The reference tests exercise a second, minimal child to check that parent requirements apply independently of the AAP tally. The child is a conformance example only. To compare this approach with other proposals, see the [research review](docs/RESEARCH.md).

## 8. Local capability discovery

A receiver can export a capability document with `describe`. The host transfers this document to a sender. It is a snapshot of one operation. The reference CLI does not look up network addresses, fetch remote configuration or authenticate the sender.

The fields parent, profile and operation MUST match the installed profile exactly. The supports array MUST include every inherited and profile-specific requirement. The receiver lists bindings in preference order. The sender picks the first common binding and takes the smaller of the two positive max_bytes limits. Unknown bindings are skipped. Unknown fields, unsupported versions and missing requirements fail the exchange.

```sh
bin=target/debug/ai-native-protocol
"$bin" describe > peer.json
"$bin" negotiate < peer.json
"$bin" pack-for peer.json < examples/split.json > result.json
"$bin" unpack mcp@2025-11-25 < result.json
```

Remove report-only from the supports array and repeat negotiate. Expect missing_capability and a nonzero exit code. The pack-for command repeats negotiation before emitting a result. Both the incoming decision and the reserialized payload must fit the agreed limit. The 64 KiB whole-record limit still applies.

## Built-in profiles and sessions

The CLI catalog maps local aliases to individual receiver descriptions.
The catalog is a local inventory. Negotiate one entry at a time.
All profiles inherit thread and report-only and use the same four bindings.

| Alias | Profile | Operation | Additional requirement | Thread source | Payload bytes | P2P stream |
|---|---|---|---|---|---:|---|
| decision (default) | ayllu/aap/0.1 | debate.decision | aap.tally | thread | 16384 | /ai-native/decision/0.1 |
| live | ai-native/live/0.1 | run.snapshot | run.sequence | run | 32768 | /ai-native/live/0.1 |
| offer | ai-native/offer/0.1 | service.offer | offer.fixed-price | request_id | 16384 | /ai-native/offer/0.1 |

The complete wire record MUST fit in 65536 bytes even if the payload fits
the profile. MCP duplicates data and can hit this limit earlier. Standalone
[run inspection](docs/live.md) retains its original 65536-byte limit.
A [service offer](docs/SERVICE-OFFERS.md) is informational. The offer ID
identifies a proposal within a request. Times and prices are unsigned
integers. Duration and expiration must be positive. The host MUST check
expiry, authorization, policy and budget before any acceptance.

Implementations MUST bind each session to the negotiated profile and
binding, reject a mismatched operation or thread, and revalidate every
record. They MUST renegotiate after reconnect or a capability or policy
change. The stream identifier alone grants no authorization.

## Optional binary framing

[Binary streams version 1](docs/binary.md) specify a negotiated, bounded
16-byte envelope over individual libp2p substreams. Hosts must select the
new stream ID explicitly. Existing JSON binding negotiation remains unchanged.

## Experimental compact streams

[Version 2 framing and negotiation](docs/compact.md) require dedicated stream identifiers. Version 1 peers retain the existing contract.
