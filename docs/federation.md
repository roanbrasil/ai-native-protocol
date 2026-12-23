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

## Go and Java buyers

Use the same provider, dedicated buyer certificate and server fingerprint
described above. Both clients query up to 64 peers concurrently on each
lookup. Results contain matching providers sorted by price then name, and a
separate list of unavailable providers. An empty match list with failures
does not establish that a service is unavailable everywhere. Query again
before selecting a provider after a long delay.

### Go 1.18+

See the [runnable buyer](../sdk/go/cmd/marketcheck/main.go) for certificate
loading. Import the Go module as an. Set cfg.RootCAs and cfg.Certificates
on a verified tls.Config. Inside a function returning error, use a unique
requestID per negotiation and a caller-controlled context.

```go
p := an.Provider{Name:"north", Address:"agent.example.org:9444",
    Fingerprint:os.Getenv("PROVIDER_SHA256"), TLS:cfg}
matches, failed, err := an.FindProviders(ctx, []an.Provider{p}, "java.review", 10)
if err != nil { return err }
if len(matches) == 0 { return fmt.Errorf("no match, failed providers %v", failed) }
offer, err := p.Quote(ctx, requestID, "java.review", matches[0].Price)
if err != nil { return err }
fmt.Println(offer.ID, offer.Price)
// After authorization and storage of the exact offer:
// receipt, err := p.Accept(ctx, offer, matches[0].Price)
return nil
```

### Java 17+

Use the [Java buyer example](../sdk/tests/MarketCheck.java) for TLS setup.
Provide an SSLContext with client keys and server trust configured.
The caller owns the executor. Keep it running until all futures complete.
The example waits on the caller thread. For asynchronous applications
compose futures with thenCompose instead of joining from the I/O pool.

```java
var pool = Executors.newFixedThreadPool(4);
try {
    var p = new AnpMarket("north", "agent.example.org", 9444,
        System.getenv("PROVIDER_SHA256"), tls, pool);
    var result = AnpMarket.find(List.of(p), "java.review", 10).join();
    if (result.matches().isEmpty()) throw new IllegalStateException("No match");
    long price = result.matches().get(0).price();
    var offer = p.quote(UUID.randomUUID().toString(), "java.review", price).join();
    System.out.println(offer.id());
    // After authorization and storage of the exact offer:
    // String receipt = p.accept(offer, price).join();
} finally {
    pool.shutdown();
}
```

Both clients return the accepted offer ID. Never automatically accept a
replacement quote after a timeout. Run `bash tools/sdk-check.sh` to exercise
Node, Go and Java buyers against one Python provider and check the number
of accepted database records after concurrent retries.

## Optional counteroffers in 0.2.0

Providers keep fixed prices unless a floor is configured for the capability.
For example, change the provider initialization to

```python
provider = Provider("north", {"java.review": 100}, [os.environ["BUYER_SHA256"]],
                    "north.db", floors={"java.review": 60})
```

An authorized buyer can ask for a lower price without accepting a job.
A bid of 50 against 100 returns 75. Bidding 40 against 75 returns 60.
The provider rounds the midpoint down to whole US cents and never goes
below its floor. The floor is local policy and is not advertised. Reapply
floors on every publish and restart. The policy allows three revisions per
request. Only send counter requests to endpoints configured for this extension.

| SDK | Ask for a revision | Explicit acceptance after approval |
|---|---|---|
| Python | revised = await directory.counter(offer, 50) | await directory.accept(revised, 75) |
| Node | const revised = await directory.counter(offer, 50) | await directory.accept(revised, 75) |
| Go | revised, err := p.Counter(ctx, offer, 50) | receipt, err := p.Accept(ctx, revised, 75) |
| Java | var revised = p.counter(offer, 50).join() | p.accept(revised, 75).join() |

The counter request carries op, request_id, capability, the current offer id
and a nonnegative integer bid below the current price. A successful response
is a new quote with the same request ID, capability, agent, duration and
expiry. The old ID cannot be accepted. Retrying the same bid against the
same parent returns the existing revision while it remains current, valid
and unaccepted. Earlier revisions cannot overwrite later decisions.
Changing the active floor or list price blocks acceptance of pending revisions.
Acceptance remains subject to the buyer's budget. Never automatically accept
or launch work when the provider replies.
