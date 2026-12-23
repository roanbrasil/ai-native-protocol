import asyncio
import hashlib
import os
import ssl
import subprocess
import tempfile
import unittest
from pathlib import Path
from contextlib import AsyncExitStack
from anp_market import Directory, Peer, Provider


def certificate(root, name):
    cert, key = root/(name+".pem"), root/(name+".key")
    subprocess.run(["openssl","req","-x509","-newkey","rsa:2048","-nodes","-keyout",key,
                    "-out",cert,"-days","1","-subj","/CN="+name,"-addext","subjectAltName=IP:127.0.0.1"],
                   check=True, stderr=subprocess.PIPE)
    return cert, key, hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert.read_text())).hexdigest()


class Market(unittest.IsolatedAsyncioTestCase):
    async def test_federation(self):
        async with AsyncExitStack() as stack:
            root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            cert, key, buyer = await asyncio.to_thread(certificate,root,"buyer")
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            ctx.load_cert_chain(cert,key)
            peers, providers, servers = {}, {}, {}
            for name, price in (("north",5),("south",3)):
                pem, private, fingerprint = await asyncio.to_thread(certificate,root,name)
                ctx.load_verify_locations(pem)
                tls = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH, cafile=cert)
                tls.verify_mode = ssl.CERT_REQUIRED
                tls.load_cert_chain(pem,private)
                provider = Provider(name, {"java":price}, [buyer], root/name)
                stack.callback(provider.db.close)
                server = await stack.enter_async_context(await provider.listen("127.0.0.1",0,tls))
                peers[name] = Peer("127.0.0.1", server.sockets[0].getsockname()[1], fingerprint)
                providers[name], servers[name] = provider, server
            clients = []
            if module := os.getenv("ANP_MARKET_JS"):
                clients.append(["node", "sdk/tests/market-check.cjs", module])
            if binary := os.getenv("ANP_MARKET_GO"):
                clients.append([binary])
            if cp := os.getenv("ANP_MARKET_JAVA"):
                clients.append(["java", "-cp", cp, "MarketCheck"])
            for count, cmd in enumerate(clients, 1):
                north = peers["north"]
                process = await asyncio.create_subprocess_exec(
                    *cmd, cert, key, root/"north.pem", str(north.port), north.fingerprint)
                try:
                    self.assertEqual(await asyncio.wait_for(process.wait(), 20), 0)
                finally:
                    if process.returncode is None:
                        process.kill()
                        await process.wait()
                self.assertEqual(providers["north"].db.execute(
                    "SELECT sum(accepted) FROM quotes").fetchone(), (count,))
                print(Path(cmd[0]).name, "market receipt verified")
            directory = Directory(peers,ctx)
            self.assertEqual(await directory.refresh(), [])
            self.assertEqual(directory.find("java",5), [(3,"south"),(5,"north")])
            self.assertEqual(directory.find("java",4), [(3,"south")])
            offers = await asyncio.gather(*(directory.quote("south","job1","java",5) for _ in range(4)))
            self.assertEqual(offers, [offers[0]]*4)
            offer = offers[0]
            with self.assertRaises(ValueError):
                await directory.accept(offer,2)
            with self.assertRaises(ValueError):
                await directory.accept(dict(offer, capability="python"),5)
            receipts = await asyncio.gather(*(directory.accept(o,5) for o in offers))
            self.assertEqual(receipts, [{"accepted":offer["id"]}]*4)
            self.assertEqual(providers["south"].db.execute("SELECT sum(accepted) FROM quotes").fetchone(),(1,))
            providers["south"].db.close()
            recovered = Provider("south", {"java":3}, [buyer], root/"south")
            stack.callback(recovered.db.close)
            receipt = recovered._apply(buyer, dict(op="accept", request_id="job1", id=offer["id"],
                                                   capability="java", usd_cents=3))
            self.assertEqual(receipt, receipts[0])
            stale = await directory.quote("north","job2","java",5)
            providers["north"].publish({"python":4})
            with self.assertRaises(ValueError):
                await directory.accept(stale,5)
            servers["south"].close()
            await servers["south"].wait_closed()
            self.assertEqual(await directory.refresh(),["south"])
            self.assertEqual(directory.find("java",5),[])
            self.assertEqual(directory.find("python",5),[(4,"north")])
            directory.expires = 0
            self.assertEqual(directory.find("python",5),[])
            directory.peers["north"] = Peer("127.0.0.1",peers["north"].port,peers["south"].fingerprint)
            self.assertEqual(await directory.refresh(),["north","south"])


if __name__ == "__main__":
    unittest.main()
