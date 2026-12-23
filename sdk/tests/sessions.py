import asyncio
import json
import os
import ssl
import subprocess
import tempfile
import threading
import unittest
from contextlib import aclosing
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from anp_session import connect, discover, hello, negotiate, subscribe
from anp_studio import Studio

BIN = os.path.join(os.environ.get("CARGO_TARGET_DIR", "target"), "debug/ai-native-protocol")
LIVE = Path("examples/live.json").read_bytes()


class Sessions(unittest.IsolatedAsyncioTestCase):
    def test_reference(self):
        for code, profile in enumerate(("decision", "live", "offer"), 1):
            result = subprocess.check_output([BIN, "binary", "hello", profile, "zlib"])
            self.assertEqual(json.loads(result), hello(code, True))

    async def test_reconnect(self):
        count = []
        errors = []

        async def peer(reader, writer):
            try:
                session = await negotiate(reader, writer, 2, True)
                count.append(1)
                await session.send(42, LIVE)
            except ValueError:
                pass  # incompatible offer probe
            except Exception as exc:
                errors.append(exc)
            finally:
                writer.close()

        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                            "-keyout", "key", "-out", "cert", "-days", "1",
                            "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1"],
                           cwd=tmp, check=True, stderr=subprocess.PIPE)
            tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            tls.load_cert_chain(tmp+"/cert", tmp+"/key")
            ctx = ssl.create_default_context(cafile=tmp+"/cert")
            async with await asyncio.start_server(peer, "127.0.0.1", 0, ssl=tls) as server:
                addr = server.sockets[0].getsockname()
                self.assertEqual(await discover([addr], ctx, 3), {addr: None})
                self.assertEqual(await discover([addr], ctx, 2), {addr: 32768})
                async with connect(*addr, ctx, 2, True) as session:
                    self.assertTrue(session.compression)
                    self.assertEqual(await session.receive(42), LIVE)
                    with self.assertRaises(ValueError):
                        await session.send(42, bytes(32769))
                async with aclosing(subscribe(addr, ctx, 2, 42, retries=1)) as records:
                    self.assertEqual(await anext(records), LIVE)
                    self.assertEqual(await anext(records), LIVE)
                    with self.assertRaises(asyncio.IncompleteReadError):
                        await anext(records)
                self.assertEqual(len(count), 4)
                self.assertFalse(errors)

    def test_studio(self):
        commands = []
        expected = json.loads(LIVE)

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path != "/api/live" or self.headers["X-Aide-Token"] != "fixture":
                    return self.send_error(403)
                self.send_response(200)
                self.end_headers()
                steps = [dict(agent=a, task="private") for a in expected["agents"]]
                self.wfile.write(json.dumps(dict(current=dict(run=expected["run"],
                    events=expected["events"], steps=steps))).encode())

            def do_POST(self):
                commands.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                self.do_GET()

        with HTTPServer(("127.0.0.1", 0), Handler) as server:
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                studio = Studio(f"http://127.0.0.1:{server.server_port}", "fixture")
                snapshot = studio.snapshot()
                self.assertEqual(snapshot, expected)
                subprocess.run([BIN, "inspect-run"], input=json.dumps(snapshot).encode(), check=True)
                studio.command("cancel", expected["run"], 1)
                self.assertEqual(commands, [dict(action="cancel", run=expected["run"], step=1)])
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    unittest.main()
