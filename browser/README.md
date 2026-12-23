# Browser interoperability over HTTP/3

This optional 0.2.0 prototype connects a Chrome tab to a single Rust process over WebTransport. It is separate from native libp2p QUIC. It does not speak Yamux, multistream-select, GossipSub or Kademlia. The browser receives an advertised profile and selects the existing A2A decision payload binding. No agents are invoked.

## Run the test

From the repository root on Linux, install Rust stable, Python 3 with venv, GNU timeout and Google Chrome stable with WebTransport enabled. Allow local UDP. The test uses the installed Chrome channel rather than downloading a browser.

```sh
python3 -m venv .venv
source .venv/bin/activate
python3 -m pip install playwright==1.63.0
bash tools/conformance.sh browser
```

The harness serves a minimal page and [client module](client.js) on a random 127.0.0.1 HTTP port. The browser must treat this loopback origin as a secure context. [Rust](src/main.rs) listens on a separate ephemeral UDP port. The launcher passes the exact allowed origin to Rust and supplies the browser with the HTTPS URL and SHA-256 certificate pin from the child process. Each run generates a new certificate. No certificate exceptions or external DNS records are needed.

## Exchange

```js
import {openSession, exchange, pack} from "./client.js";
const session = await openSession(url, pin);
try {
    const capabilities = await exchange(session, "describe");
    const validated = await exchange(session, pack(capabilities, decision));
    console.log(validated.status);
} finally {
    session.close();
}
```

Use the [split decision](../examples/split.json) as decision. Supply url and pin through a trusted launcher. Each bidirectional stream carries one UTF-8 request followed by FIN and one response followed by FIN. There is no additional length prefix. The request is either the literal describe or the a2a@1.0 envelope. Rust revalidates the envelope using the core profile. A successful response contains the validated decision, including all ballots. It does not acknowledge persistence. Errors start with `error:`. Unsupported browsers fail with unsupported_transport before opening a connection. There is no silent HTTP downgrade.

The fixture bounds the session to 16 streams total and four concurrent workers. It accepts at most 64 KiB per request with a three-second worker deadline and a ten-second idle accept deadline. The application profile can impose a lower payload ceiling. The browser test verifies origin and path rejection, a missing WebTransport API, incompatible bindings, concurrent progress while one request is incomplete, cancellation, malformed and oversized input, a falsely verified vote and an intact decision after these failures.

## Deployment boundary

This is a single-session loopback test. An origin check does not authenticate a user. Do not expose the fixture as a public gateway. A deployed host would need a trusted certificate distribution mechanism, authenticated sessions, per-operation authorization, resource limits across clients and a defined recovery policy.
