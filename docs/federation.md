# Federated discovery and asynchronous service quotes

The experimental Python control service uses a dedicated mutual TLS port.
It is independent of the binary v1 report stream. Each provider owns its
catalog and SQLite file. Buyers refresh directly from pinned providers.
No central database, forwarding or shared service credentials are required.

## Provision the peers

Run from the checkout with Python 3.10+ and PYTHONPATH=sdk/python.
Use distinct certificates with appropriate server and client usages from
a dedicated CA. Obtain each peer's SHA-256 certificate fingerprint from
a trusted administrator. The examples expect lowercase hex without colons.
Set BUYER_SHA256 on the provider and PROVIDER_SHA256 on the buyer.
For your own certificate the command is

```sh
openssl x509 -in provider.pem -outform DER | openssl dgst -sha256
```

The server certificate must include the host used by the client. Replace
documentation addresses and paths before running. Use a private directory
for the database and keep keys outside the checkout.

## Provider

```python
import asyncio, os, ssl
from anp_market import Provider

async def main():
    tls = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH, cafile="ca.pem")
    tls.verify_mode = ssl.CERT_REQUIRED
    tls.load_cert_chain("provider.pem", "provider.key")
    provider = Provider("north", {"java.review": 5}, [os.environ["BUYER_SHA256"]], "north.db")
    try:
        async with await provider.listen("192.0.2.10", 9444, tls) as server:
            await server.serve_forever()
    finally:
        provider.db.close()

asyncio.run(main())
```

Use provider.publish({"java.review": 6}) to replace the catalog. Publish
an empty dictionary to withdraw all offers. Existing accepted receipts
remain available. A pending quote becomes unusable while its price differs
from the catalog or its capability is absent.

## Buyer

```python
import asyncio, os, ssl, uuid
from anp_market import Directory, Peer

async def main():
    tls = ssl.create_default_context(cafile="ca.pem")
    tls.load_cert_chain("buyer.pem", "buyer.key")
    peers = {"north": Peer("agent.example.org", 9444, os.environ["PROVIDER_SHA256"])}
    directory = Directory(peers, tls)
    print("Unavailable peers", await directory.refresh())
    candidates = directory.find("java.review", budget=10)
    if not candidates:
        return
    price, provider = candidates[0]
    request = uuid.uuid4().hex
    offer = await directory.quote(provider, request, "java.review", budget=price)
    print(offer)
    # Only after authorization for this exact offer and budget:
    # receipt = await directory.accept(offer, budget=price)

asyncio.run(main())
```

Refresh every 15 seconds while discovering. The cache expires after 30
seconds and a failed refresh removes the affected peer. Up to 64 configured
peers each expose up to 128 exact capability names. Ranking uses price in
US cents then provider ID. This is direct federation without consensus,
transitive replication or natural-language matching.

## Wire and recovery

Each connection carries one request and one response. Both use a four-byte
big-endian length and up to 65536 UTF-8 bytes encoding a JSON pair
["ai-native/market/0.1", object]. Operations are list, quote (request_id,
capability), and accept (request_id, id, capability, usd_cents).
An authenticated certificate fingerprint scopes each request ID. A quote
lasts 60 seconds and uses the [offer fields](SERVICE-OFFERS.md). The demo
duration is 30000 ms. Acceptance commits a SQLite receipt before replying.

Persist the original offer and request ID before acceptance. If the
response is lost, reconcile using the same authorized acceptance and
identity. Never switch providers on an ambiguous outcome. Certificate
rotation changes the buyer identity. Plan reconciliation before rotation.
No funds are reserved, no tools run and no external payment occurs.
Budget checks are per offer. Operators still need aggregate budgets,
rate limits, retention and backup policies. The service has no DIAL
compatibility claim.

## Test

```sh
PYTHONPATH=sdk/python python3 sdk/tests/market.py
```

This creates two loopback providers with independent certificates and files.
It checks price ranking, identity rejection, concurrent duplicate requests,
withdrawal, stale offers, unavailable peers and lease expiry.

## TypeScript buyer on Node

Import [Directory](../sdk/typescript/market.ts) from the Node SDK. Run
`npm ci --prefix sdk/typescript` to install TypeScript and Node types.
Give the buyer a distinct client certificate, private key and trusted CA.
Use the provider's certificate fingerprint, not the CA fingerprint.

```ts
import { readFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { Directory } from "./sdk/typescript/market";

async function requestReview() {
  const directory = new Directory({
    north: {
      host: "agent.example.org", port: 9444,
      ca: readFileSync("ca.pem"), cert: readFileSync("buyer.pem"),
      key: readFileSync("buyer.key"),
      fingerprint: process.env.PROVIDER_SHA256 ?? "",
    },
  });
  const unavailable = await directory.refresh();
  if (unavailable.length) console.warn("Unavailable", unavailable);
  const [best] = directory.find("java.review", 10);
  if (!best) return;
  const offer = await directory.quote(best.agent, randomUUID(), "java.review", best.price);
  console.log(offer);
  // After approval and durable storage of this offer:
  // const receiptId = await directory.accept(offer, best.price);
}
requestReview().catch(console.error);
```

Concurrent refreshes share a promise. Acceptance requires an explicit call.
The returned string is the accepted offer ID. Run `bash tools/sdk-check.sh`
to verify the Node buyer against the Python server using temporary certificates.
