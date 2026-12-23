# Research behind AI Native Protocol

## Has anyone proposed this before?

There are close precedents for protocol negotiation and for communication designed around models. The sources below do not establish an accepted standard named AI Native Protocol that defines this project's envelope. We make no priority claim for the name or the architecture.

A search of arXiv, IETF drafts and public GitHub repositories covered “AI Native Protocol”, “AI-native communication protocol”, “agent meta protocol” and “agent interoperability”. This is a focused review. A matching repository name alone does not establish compatibility.

## Closest prior work

| Source | What it contributes | Design consequence |
| --- | --- | --- |
| [A Scalable Communication Protocol for Networks of Large Language Models](https://arxiv.org/abs/2410.11905) | Agora explores a meta-protocol for choosing how language model agents communicate. | Prefer an existing compatible representation. Our bridge uses explicit offers and deterministic selection. |
| [Agent Network Protocol white paper](https://arxiv.org/abs/2508.00007) and [meta-protocol specification](https://github.com/agent-network-protocol/AgentNetworkProtocol/blob/main/06-anp-agent-communication-meta-protocol-specification.md) | ANP describes agent interconnection and negotiation of profiles and interfaces. | Keep the identifier ai-native distinct from ANP. The host supplies capabilities in this release. |
| [LLM Delegate Protocol](https://arxiv.org/abs/2603.08852) | This preprint explicitly describes an AI-native communication protocol and explores model identity, calibration and cost. | A ballot identifies an agent and model. We leave capability claims and performance evaluation outside the tally. |
| [A survey of agent interoperability protocols](https://arxiv.org/abs/2505.02279) | Compares MCP, ACP, A2A and ANP. | Distinguish a native protocol, a data representation and a host's delivery responsibilities. |
| [AI Agent Interoperable Protocol Framework](https://datatracker.ietf.org/doc/html/draft-zahed-agent-comm-framework-01) | An individual Internet-Draft proposes layers for inter-domain communication. It has no IETF endorsement. | Separate application validation from discovery, identity and transport. |

The [AI-Native Capability Protocol repository](https://github.com/gesucreative-hub/ai-native-protocol) shares the repository name. Its README describes two skills that inspect and refresh a local registry of development capabilities. This project carries a report between applications.

## A testable question

Can a child profile preserve the meaning of a decision after multiple conversions while retaining every mandatory parent constraint?

A useful baseline is a direct mapping between the same formats. Feed both approaches identical decisions. Include unanimous votes, disagreements, abstentions, duplicate voters and changes to the declared winner. Record false acceptance, false rejection, changes in the decoded JSON, bytes added and round-trip latency. Repeat with independently written encoders to expose assumptions about ordering and escaping.

The current [test suite](../src/lib.rs) checks selected conformance cases, and the [SDK check](../check_bridge.py) exercises a synthetic split vote. They establish behavior for those examples. They do not measure general interoperability, performance gains or adoption.
