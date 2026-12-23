# Binary framing SDKs

See the [Python session tutorial](../docs/sessions.md) for TLS, discovery and reconnection.

Use these source libraries to exchange version 1 frames. They are independent
of the Rust runtime. The public API takes the profile code, expected channel,
bytes and a boolean for negotiated zlib. Use 1 for a decision, 2 for a run and
3 for a fixed-price offer. The last argument defaults to false in TypeScript
and Python. Examples assume the working directory is the repository root.

These are framing libraries. The host must validate the application schema,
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

## Cross-language verification

Run `bash tools/sdk-check.sh` with Cargo, Python, Go, Node/npm and a JDK.
It builds the CLIs in a temporary directory, verifies the original payload
for every encoder/decoder pair and checks rejection of malformed frames.
Compare decoded data since valid zlib streams can differ between encoders.
