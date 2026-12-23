import { connect } from "node:tls";
import { createHash } from "node:crypto";
import { once } from "node:events";
import type { Endpoint } from "./session";

export type Provider = Endpoint & { fingerprint: string };
export type Offer = Readonly<{
  id: string; agent: string; request_id: string; capability: string;
  usd_cents: number; duration_ms: number; expires_at: number;
}>;

function identifier(value: unknown): string {
  if (typeof value !== "string" || !/^[a-zA-Z0-9_.:-]{1,128}$/.test(value))
    throw Error("invalid identifier");
  return value;
}

function amount(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0)
    throw Error("invalid amount");
  return value;
}

const protocol = "ai-native/market/0.1";

async function call(peer: Provider, request: object) {
  const {host, port, ca, cert, key, fingerprint} = peer;
  const socket = connect({host, port, ca, cert, key, rejectUnauthorized: true});
  const timer = setTimeout(() => socket.destroy(Error("market timeout")), 5000);
  try {
    await once(socket, "secureConnect");
    const actual = createHash("sha256").update(socket.getPeerCertificate().raw).digest("hex");
    if (actual !== fingerprint) {
      socket.end();
      await once(socket, "finish");
      throw Error("provider identity mismatch");
    }
    const data = Buffer.from(JSON.stringify([protocol, request]));
    const header = Buffer.alloc(4);
    header.writeUInt32BE(data.length);
    socket.write(Buffer.concat([header, data]));
    const buffer = Buffer.alloc(65540);
    let used = 0;
    for await (const bytes of socket) {
      if (used + bytes.length > buffer.length) throw Error("response limit");
      used += bytes.copy(buffer, used);
      if (used < 4) continue;
      const size = buffer.readUInt32BE();
      if (!size || size > 65536 || used > size + 4) throw Error("invalid length");
      if (used < size + 4) continue;
      const message = JSON.parse(new TextDecoder("utf8", {fatal:true}).decode(buffer.subarray(4,used)));
      if (!Array.isArray(message) || message.length !== 2 || message[0] !== protocol ||
          !message[1] || typeof message[1] !== "object" || Array.isArray(message[1]) ||
          "error" in message[1]) throw Error("market request rejected");
      return message[1];
    }
    throw Error("truncated response");
  } finally {
    clearTimeout(timer);
    socket.destroy();
  }
}

export class Directory {
  private peers = new Map<string, Provider>();
  private entries = new Map<string, Map<string,number>>();
  private expires = 0;
  private pending?: Promise<string[]>;

  constructor(peers: Record<string,Provider>) {
    if (Object.keys(peers).length > 64) throw Error("peer limit");
    for (const [name, peer] of Object.entries(peers)) {
      if (!peer.cert || !peer.key || !/^[0-9a-f]{64}$/.test(peer.fingerprint))
        throw Error("expected client credentials and provider fingerprint");
      this.peers.set(identifier(name), {...peer});
    }
  }

  refresh(): Promise<string[]> {
    return this.pending ??= this.poll().finally(() => { this.pending = undefined; });
  }

  private async poll() {
    const entries = new Map<string, Map<string,number>>();
    await Promise.all([...this.peers].map(async ([name,peer]) => {
      try {
        const {agent,prices} = await call(peer,{op:"list"});
        if (agent !== name || !prices || typeof prices !== "object" ||
            Array.isArray(prices) || Object.keys(prices).length > 128) return;
        entries.set(name,new Map(Object.entries(prices).map(([k,v]) => [identifier(k),amount(v)])));
      } catch { /* A failed peer loses its lease on refresh. */ }
    }));
    this.entries = entries;
    this.expires = performance.now() + 30000;
    return [...this.peers.keys()].filter(name => !entries.has(name)).sort();
  }

  find(capability: string, budget: number) {
    identifier(capability);
    amount(budget);
    const matches: {agent:string; price:number}[] = [];
    if (performance.now() < this.expires) {
      for (const [agent,prices] of this.entries) {
        const price = prices.get(capability);
        if (price !== undefined && price <= budget) matches.push({agent,price});
      }
    }
    return matches.sort((a,b) => a.price-b.price || (a.agent < b.agent ? -1 : 1));
  }

  async quote(agent: string, request_id: string, capability: string, budget: number): Promise<Offer> {
    if (!this.find(capability,budget).some(p => p.agent === agent))
      throw Error("refresh or select another provider");
    const offer = await call(this.peers.get(agent)!,{op:"quote",request_id:identifier(request_id),capability});
    if (Object.keys(offer).length !== 7 || offer.agent !== agent ||
        offer.request_id !== request_id || offer.capability !== capability ||
        amount(offer.usd_cents) > budget || !amount(offer.duration_ms) ||
        amount(offer.expires_at) <= Date.now()/1000) throw Error("unacceptable offer");
    identifier(offer.id);
    return Object.freeze(offer);
  }

  async counter(prior: Offer, bid: number): Promise<Offer> {
    const peer = this.peers.get(prior.agent);
    if (!peer || amount(bid) >= amount(prior.usd_cents)) throw Error("invalid counter");
    const next = await call(peer,{op:"counter",id:identifier(prior.id),
      request_id:identifier(prior.request_id),capability:identifier(prior.capability),bid});
    if (Object.keys(next).length !== 7 || identifier(next.id) === prior.id ||
        amount(next.usd_cents) < bid || next.usd_cents >= prior.usd_cents ||
        next.agent !== prior.agent || next.request_id !== prior.request_id ||
        next.capability !== prior.capability || next.duration_ms !== prior.duration_ms ||
        amount(next.expires_at) !== prior.expires_at || next.expires_at <= Date.now()/1000)
      throw Error("invalid revision");
    return Object.freeze(next);
  }

  async accept(offer: Offer, budget: number): Promise<string> {
    const peer = this.peers.get(offer.agent);
    if (!peer || amount(offer.usd_cents) > amount(budget)) throw Error("invalid provider or budget");
    const receipt = await call(peer,{op:"accept",id:identifier(offer.id),
      request_id:identifier(offer.request_id), capability:identifier(offer.capability),
      usd_cents:offer.usd_cents});
    if (receipt.accepted !== offer.id || Object.keys(receipt).length !== 1)
      throw Error("invalid receipt");
    return offer.id;
  }
}
