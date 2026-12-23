"""Run three real SDKs against the same TLS peer, including profile mismatches."""
import asyncio
import ssl
import subprocess
import sys
from pathlib import Path
from anp_session import negotiate

tmp = Path(sys.argv[1])
clients = [[str(tmp/"sessioncheck")],
           ["java", "-cp", str(tmp)+":"+sys.argv[2], "SessionCheck"],
           ["node", "sdk/tests/session-check.cjs", str(tmp/"session.js")]]


async def main():
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                    "-keyout", "key", "-out", "cert", "-days", "1",
                    "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1"],
                   cwd=tmp, check=True, stderr=subprocess.PIPE)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(tmp/"cert", tmp/"key")
    for code in (1, 2, 3):
        for cmd in clients:
            done = asyncio.get_running_loop().create_future()
            async def handle(reader, writer):
                try:
                    session = await negotiate(reader, writer, code, True)
                    if not session.compression:
                        return
                    payload = b"interop" * 500
                    await session.send(42, payload)
                    if await session.receive(42) != payload:
                        raise AssertionError("payload mismatch")
                    done.set_result(True)
                except Exception as exc:
                    done.set_exception(exc)
                finally:
                    writer.close()
            async with await asyncio.start_server(handle, "127.0.0.1", 0, ssl=tls) as server:
                port = server.sockets[0].getsockname()[1]
                process = await asyncio.create_subprocess_exec(*cmd, str(tmp/"cert"), str(port), str(code))
                try:
                    if await asyncio.wait_for(process.wait(), 20) != 0:
                        raise AssertionError("SDK failed")
                    await asyncio.wait_for(done, 5)
                finally:
                    if process.returncode is None:
                        process.kill()
                        await process.wait()
    for cmd in clients:
        async def mismatch(reader, writer):
            try:
                await negotiate(reader, writer, 1, True)
            except ValueError:
                pass
            finally:
                writer.close()
        async with await asyncio.start_server(mismatch, "127.0.0.1", 0, ssl=tls) as server:
            port = server.sockets[0].getsockname()[1]
            process = await asyncio.create_subprocess_exec(*cmd, str(tmp/"cert"), str(port), "2",
                                                            stderr=asyncio.subprocess.DEVNULL)
            try:
                if await asyncio.wait_for(process.wait(), 20) == 0:
                    raise AssertionError("accepted an incompatible profile")
            finally:
                if process.returncode is None:
                    process.kill()
                    await process.wait()
    print("3 incompatible profile checks passed")
    print("9 TLS profile discovery and bidirectional session checks passed")


asyncio.run(main())
