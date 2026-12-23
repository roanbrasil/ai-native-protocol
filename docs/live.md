# Run snapshots

Send one UTF-8 JSON object per snapshot, up to 65536 bytes.
See [the example](../examples/live.json). This optional application record
does not change existing negotiation or authorize tool execution.

- protocol is exactly ai-native/live/0.1. The run identifier and each
  agent label contain 1–64 ASCII letters, digits, dots, underscores or
  hyphens. Use opaque labels. The ordered agents array has 1–6 entries.
- events contains the full prefix of 1–256 records. seq starts at 1
  without gaps. ms is elapsed time, a nondecreasing safe unsigned JSON
  integer. step is a zero-based index. Unknown fields are rejected.
- started begins step zero. tool reports activity on a running step.
  waiting ends a nonfinal step pending human review. Only an authorized
  handoff may emit started for the next step. A final running step can
  emit completed. A running step can fail with failed. Either running
  or waiting can terminate with cancelled. Terminal states are final.

Call live::inspect to reconstruct the current agent, status and position.
Authenticate the sender separately and compare the previous prefix before
accepting a longer snapshot. Validation alone cannot establish authorization,
prevent replay or prove that an agent executed a task. Never put prompts,
tool arguments, credentials or responses into identifiers.
