"""Experimental mTLS control channel. No task dispatch or payments."""
import asyncio
import hashlib
import json
import re
import secrets
import sqlite3
import ssl
import struct
import time
import threading
from dataclasses import dataclass

from anp_session import _unique

PROTOCOL = "ai-native/market/0.1"


def _identifier(value):
    if not isinstance(value, str) or not re.fullmatch(r"[a-zA-Z0-9_.:-]{1,128}", value):
        raise ValueError("invalid identifier")
    return value


def _amount(n):
    if type(n) is not int or not 0 <= n <= 2**53 - 1:
        raise ValueError("invalid amount")
    return n


def _identity(writer):
    tls = writer.get_extra_info("ssl_object")
    if not tls or not tls.getpeercert(binary_form=True):
        raise ValueError("missing identity")
    return hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest()


async def _send(writer, data):
    body = json.dumps([PROTOCOL, data], allow_nan=False).encode()
    if len(body) > 65536:
        raise ValueError("record limit")
    writer.write(struct.pack(">I", len(body)) + body)
    await writer.drain()


async def _read(reader):
    size, = struct.unpack(">I", await reader.readexactly(4))
    if not 0 < size <= 65536:
        raise ValueError("record limit")
    msg = json.loads((await reader.readexactly(size)).decode(), object_pairs_hook=_unique)
    if not isinstance(msg, list) or len(msg) != 2 or msg[0] != PROTOCOL or not isinstance(msg[1], dict):
        raise ValueError("invalid message")
    return msg[1]


class Provider:
    """One provider per SQLite file. Each authenticated buyer has its own request IDs."""
    def __init__(self, name, prices, buyers, database, *, floors=None):
        self.name = _identifier(name)
        self.buyers = frozenset(buyers)
        self._lock = threading.RLock()
        self.publish(prices, floors=floors)
        self.db = sqlite3.connect(database, timeout=.2, check_same_thread=False)
        self.db.execute("""CREATE TABLE IF NOT EXISTS quotes(
            buyer TEXT, request TEXT, quote TEXT, accepted INTEGER DEFAULT 0,
            PRIMARY KEY (buyer,request))""")

        self.db.execute("""CREATE TABLE IF NOT EXISTS counter_rounds(
            buyer TEXT, request TEXT, parent TEXT, bid INTEGER, list_price INTEGER,
            floor INTEGER, response TEXT, PRIMARY KEY (buyer, request, parent))""")

    def publish(self, prices, *, floors=None):
        if len(prices) > 128:
            raise ValueError("catalog limit")
        catalog = {_identifier(k): _amount(v) for k, v in prices.items()}
        minimum = {_identifier(k): _amount(v) for k, v in (floors or {}).items()}
        if any(k not in catalog or v > catalog[k] for k,v in minimum.items()):
            raise ValueError("invalid floor")
        with self._lock:
            self.prices, self.floors = catalog, minimum

    def _apply(self, buyer, msg):
        if buyer not in self.buyers:
            raise ValueError("unauthorized")
        if msg == {"op": "list"}:
            return {"agent": self.name, "prices": self.prices}
        request = _identifier(msg.get("request_id"))
        key = buyer, request
        with self._lock, self.db:
            self.db.execute("BEGIN IMMEDIATE")
            row = self.db.execute("SELECT quote,accepted FROM quotes WHERE buyer=? AND request=?", key).fetchone()
            now = int(time.time())
            if msg.get("op") == "quote":
                capability = _identifier(msg.get("capability"))
                if row:
                    quote = json.loads(row[0])
                    if capability != quote["capability"]:
                        raise ValueError("request conflict")
                    return quote
                if capability not in self.prices:
                    raise ValueError("unknown capability")
                quote = dict(id=secrets.token_hex(16), agent=self.name, request_id=request,
                             capability=capability, usd_cents=self.prices[capability],
                             duration_ms=30000, expires_at=now+60)
                self.db.execute("INSERT INTO quotes(buyer,request,quote) VALUES(?,?,?)",
                                (*key, json.dumps(quote)))
                return quote
            if not row or msg.get("op") not in ("accept", "counter"):
                raise ValueError("unknown request")
            quote = json.loads(row[0])
            cap = quote["capability"]
            price, floor = self.prices.get(cap), self.floors.get(cap)
            rounds = self.db.execute(
                "SELECT parent,bid,list_price,floor,response FROM counter_rounds WHERE buyer=? AND request=?",
                key).fetchall()
            if msg["op"] == "counter":
                if (row[1] or quote["agent"] != self.name or cap != msg.get("capability")
                        or now >= quote["expires_at"] or floor is None):
                    raise ValueError("counter unavailable")
                bid = _amount(msg.get("bid"))
                for parent, previous, original, minimum, response in rounds:
                    if price != original or minimum != floor:
                        raise ValueError("policy changed")
                    if parent == msg.get("id"):
                        if previous == bid and json.loads(response) == quote:
                            return quote
                        raise ValueError("superseded offer")
                current = quote["usd_cents"]
                if (quote["id"] != msg.get("id") or len(rounds) >= 3 or bid >= current
                        or current <= floor or (not rounds and current != price)):
                    raise ValueError("invalid counter")
                revised = dict(quote, id=secrets.token_hex(16), usd_cents=max(floor, (current + bid)//2))
                data = json.dumps(revised)
                self.db.execute("INSERT INTO counter_rounds VALUES(?,?,?,?,?,?,?)",
                                (*key, quote["id"], bid, price, floor, data))
                self.db.execute("UPDATE quotes SET quote=? WHERE buyer=? AND request=?", (data,*key))
                return revised
            if (quote["id"] != msg.get("id") or quote["agent"] != self.name
                    or quote["capability"] != msg.get("capability")
                    or _amount(msg.get("usd_cents")) != quote["usd_cents"]):
                raise ValueError("offer mismatch")
            if not row[1]:
                if (now >= quote["expires_at"] or (not rounds and price != quote["usd_cents"])
                        or any(r[2:4] != (price, floor) for r in rounds)):
                    raise ValueError("obsolete offer")
                self.db.execute("UPDATE quotes SET accepted=1 WHERE buyer=? AND request=?", key)
            return {"accepted": quote["id"]}

    async def _serve(self, reader, writer):
        buyer = _identity(writer)
        if buyer not in self.buyers:
            return
        msg = await _read(reader)
        try:
            response = await asyncio.to_thread(self._apply, buyer, msg)
        except (ValueError, sqlite3.Error):
            response = {"error": "rejected"}
        await _send(writer, response)

    async def _handle(self, reader, writer):
        try:
            await asyncio.wait_for(self._serve(reader, writer), 5)
        except (OSError, asyncio.TimeoutError, asyncio.IncompleteReadError, ValueError, RecursionError):
            pass
        finally:
            writer.close()

    async def listen(self, host, port, context):
        if context.verify_mode != ssl.CERT_REQUIRED:
            raise ValueError("client certificates required")
        return await asyncio.start_server(self._handle, host, port, ssl=context, ssl_handshake_timeout=5)


@dataclass(frozen=True)
class Peer:
    host: str
    port: int
    fingerprint: str


class Directory:
    """Direct federation. Each peer is authoritative only for its own services."""
    def __init__(self, peers, context):
        if len(peers) > 64 or not context.check_hostname or context.verify_mode != ssl.CERT_REQUIRED:
            raise ValueError("expected up to 64 verified endpoints")
        self.peers = {_identifier(name): peer for name, peer in peers.items()}
        self.context = context
        self.entries = {}
        self.lock = asyncio.Lock()

    async def _call(self, name, msg):
        peer = self.peers[name]
        async def exchange():
            reader, writer = await asyncio.open_connection(peer.host, peer.port, ssl=self.context)
            try:
                if _identity(writer) != peer.fingerprint:
                    raise ValueError("provider identity mismatch")
                await _send(writer, msg)
                result = await _read(reader)
                if "error" in result:
                    raise ValueError("request rejected")
                return result
            finally:
                writer.close()
        return await asyncio.wait_for(exchange(), 5)

    async def refresh(self):
        async def poll(name):
            try:
                doc = await self._call(name, {"op": "list"})
                prices = doc.get("prices")
                if doc.get("agent") != name or not isinstance(prices, dict) or len(prices) > 128:
                    return None
                return name, {_identifier(k): _amount(v) for k,v in prices.items()}
            except (ValueError, OSError, asyncio.TimeoutError, asyncio.IncompleteReadError, RecursionError):
                return None
        async with self.lock:
            results = await asyncio.gather(*(poll(name) for name in self.peers))
            self.entries = dict(r for r in results if r)
            self.expires = time.monotonic() + 30
            return sorted(self.peers.keys() - self.entries.keys())

    def find(self, capability, budget):
        _identifier(capability)
        _amount(budget)
        if not self.entries or time.monotonic() >= self.expires:
            return []
        return sorted((p[capability], name) for name,p in self.entries.items()
                      if capability in p and p[capability] <= budget)

    async def quote(self, name, request_id, capability, budget):
        if not any(n == name for _, n in self.find(capability, budget)):
            raise ValueError("refresh or select another provider")
        offer = await self._call(name, dict(op="quote", request_id=_identifier(request_id),
                                           capability=capability))
        if (set(offer) != {"id","agent","request_id","capability","usd_cents","duration_ms","expires_at"}
                or offer["agent"] != name or offer["request_id"] != request_id
                or offer["capability"] != capability or _amount(offer["usd_cents"]) > budget
                or not _amount(offer["duration_ms"]) or _amount(offer["expires_at"]) <= time.time()):
            raise ValueError("unacceptable offer")
        _identifier(offer["id"])
        return offer

    async def counter(self, offer, bid):
        """Request a revised quote. No acceptance or payment is implied."""
        if _amount(bid) >= _amount(offer["usd_cents"]):
            raise ValueError("bid must be lower")
        result = await self._call(offer["agent"], dict(op="counter", request_id=offer["request_id"],
                                  id=offer["id"], capability=offer["capability"], bid=bid))
        if (result.keys() != offer.keys() or _identifier(result["id"]) == offer["id"]
                or not bid <= _amount(result["usd_cents"]) < offer["usd_cents"]
                or _amount(result["expires_at"]) <= time.time()
                or any(result[k] != offer[k] for k in offer if k not in ("id", "usd_cents"))):
            raise ValueError("invalid revision")
        return result

    async def accept(self, offer, budget):
        if _amount(offer["usd_cents"]) > _amount(budget):
            raise ValueError("budget exceeded")
        result = await self._call(offer["agent"], dict(op="accept", request_id=offer["request_id"],
                                  id=offer["id"], capability=offer["capability"], usd_cents=offer["usd_cents"]))
        if result != {"accepted": offer["id"]}:
            raise ValueError("invalid receipt")
        return result
