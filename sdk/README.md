# Binary framing and TLS session SDKs

See the [Python session tutorial](../docs/sessions.md) for TLS, discovery and reconnection.

Use these source libraries to exchange version 1 frames. They are independent
of the Rust runtime. The public API takes the profile code, expected channel,
bytes and a boolean for negotiated zlib. Use 1 for a decision, 2 for a run and
3 for a fixed-price offer. The last argument defaults to false in TypeScript
and Python. Examples assume the working directory is the repository root.

The raw encode and decode functions handle framing only. The host must validate the application schema,
check authorization and supply the negotiated policy and any smaller peer
limit. They do not start a peer, inspect user prompts or implement model
clients. Rust's [registry and CLI](../docs/binary.md) provide the reference
handshake and profile validators. Never infer permission from a header.

## Python 3

With PYTHONPATH=sdk/python the standard library is sufficient.

```python
from pathlib import Path
from ai_native import encode, decode

payload = Path("examples/live.json").read_bytes()
frame = encode(2, 42, payload, True)
assert decode(2, 42, frame, True) == payload
```

## TypeScript on Node 20+

Run npm ci in sdk/typescript. Import the source from a Node TypeScript project.

```ts
import { readFileSync } from "node:fs";
import { encode, decode } from "./sdk/typescript/ai-native";
const payload = readFileSync("examples/live.json");
const frame = encode(2, 42, payload, true);
const restored = decode(2, 42, frame, true);
```

## Go 1.18+

Use sdk/go as a local module. See cmd/check for a complete command.

```go
import an "github.com/roanbrasil/ai-native-protocol/sdk/go"

func roundTrip(payload []byte) ([]byte, error) {
    frame, err := an.Encode(2, 42, payload, true)
    if err != nil { return nil, err }
    return an.Decode(2, 42, frame, true)
}
```

Go and TypeScript return a view into an uncompressed input. Copy it before
reusing or mutating the input buffer.

## Java 17+

Compile sdk/java/AiNative.java alongside the application. No Maven artifacts
are required. The sample class uses the default package.

```java
byte[] payload = java.nio.file.Files.readAllBytes(java.nio.file.Path.of("examples/live.json"));
byte[] frame = AiNative.encode(2, 42, payload, true);
byte[] restored = AiNative.decode(2, 42, frame, true);
```

## TLS clients

Each client probes a configured host with a separate connection. Connect
again for data, validate received records, and close after any error.
Use a trusted CA and endpoint hostname. Provide client credentials when
mutual TLS is enabled. Profile 2 uses channel 42 in these examples.

| Language | Discover | Open | Send and receive |
|---|---|---|---|
| [Go](go/cmd/sessioncheck/main.go) | an.Discover(ctx, addr, cfg, 2) | an.Connect(ctx, addr, cfg, 2, true) | s.Send(42, data), s.Receive(42) |
| [TypeScript](tests/session-check.cjs) | await Session.discover(peer, 2) | await Session.connect(peer, 2, true) | await s.send(42, data), await s.receive(42) |
| [Java](tests/SessionCheck.java) | AnpSession.discover(tls, host, port, 2) | AnpSession.connect(tls, host, port, 2, true) | s.send(42, data), s.receive(42) |
| [Python](../docs/sessions.md) | await discover([peer], ctx, 2) | async with connect(*peer, ctx, 2, True) as s | await s.send(42, data), await s.receive(42) |

Java sessions use Jackson via sdk/java/pom.xml. TypeScript sessions import
sdk/typescript/session.ts. Python hosts the optional federated
directory and service negotiation API. [TypeScript buyers](../docs/federation.md#typescript-buyer-on-node) can query and accept offers on the same control port.

## Cross-language verification

Run `bash tools/sdk-check.sh` with Cargo, Python, Go, Node/npm, OpenSSL, Maven and JDK 17+.
It builds the CLIs in a temporary directory, verifies the original payload
for every encoder/decoder pair and checks rejection of malformed frames.
Compare decoded data since valid zlib streams can differ between encoders.
