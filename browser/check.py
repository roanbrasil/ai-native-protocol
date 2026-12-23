"""Run a real loopback WebTransport exchange using a disposable browser profile."""
import json
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        if self.path == "/client.js":
            body, mime = (ROOT / "client.js").read_bytes(), "text/javascript"
        elif self.path == "/":
            body, mime = b"<!doctype html><title>AI Native Protocol</title>", "text/html"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with ThreadingHTTPServer(("127.0.0.1", 0), Page) as http, sync_playwright() as pw:
    threading.Thread(target=http.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{http.server_port}"
    browser = pw.chromium.launch(channel="chrome", headless=True)
    try:
        page = browser.new_page()
        page.goto(origin, wait_until="networkidle")
        with subprocess.Popen([sys.argv[1], origin], stdout=subprocess.PIPE, text=True) as server:
            try:
                url, pin = server.stdout.readline().split(" ", 1)
                decision = json.loads((ROOT.parent / "examples/split.json").read_text())
                with ThreadingHTTPServer(("127.0.0.1", 0), Page) as other:
                    threading.Thread(target=other.serve_forever, daemon=True).start()
                    try:
                        wrong = browser.new_page()
                        wrong.goto(f"http://127.0.0.1:{other.server_port}", wait_until="networkidle")
                        wrong.evaluate("""async ([url, pin]) => {
                            const {openSession} = await import('/client.js');
                            try { await openSession(url, pin); }
                            catch { return; }
                            throw new Error("wrong origin accepted");
                        }""", [url, json.loads(pin)])
                        wrong.close()
                    finally:
                        other.shutdown()
                result = page.evaluate("""async ([url, pin, decision]) => {
                    const {openSession, pack, exchange} = await import('/client.js');
                    async function rejected(fn, reason) {
                        try { await fn(); }
                        catch (e) { if (!reason || e.message === reason) return; throw e; }
                        throw new Error("unexpected success " + reason);
                    }
                    await rejected(() => openSession(url, pin, null), "unsupported_transport");
                    await rejected(() => openSession(url + '/other', pin));
                    const session = await openSession(url, pin);
                    try {
                        const cap = await exchange(session, "describe");
                        await rejected(() => pack({...cap, bindings: []}, decision), "incompatible");
                        const cancelled = await session.createBidirectionalStream();
                        const w = cancelled.writable.getWriter();
                        await w.write(new Uint8Array([123]));
                        await Promise.race([
                            exchange(session, "describe"),
                            new Promise((_, reject) => setTimeout(() => reject(new Error("blocked")), 2000))
                        ]);
                        await w.abort();
                        await cancelled.readable.cancel();
                        await rejected(() => exchange(session, "{}"), "invalid_decision");
                        await rejected(() => exchange(session, "x".repeat(65537)), "record_too_large");
                        await rejected(() => exchange(session, pack(cap, {...decision, verified: true})), "invalid_decision");
                        return await exchange(session, pack(cap, decision));
                    } finally { session.close(); }
                }""", [url, json.loads(pin), decision])
                if result != decision or server.wait(timeout=12) != 0:
                    raise RuntimeError("decision or server failure")
                print(browser.version, "WebTransport negotiation, cancellation and split vote passed")
            finally:
                if server.poll() is None:
                    server.kill()
    finally:
        browser.close()
        http.shutdown()
