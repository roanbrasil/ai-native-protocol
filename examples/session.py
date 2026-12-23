"""Send a fixed demo run over mutual TLS. Use a dedicated lab CA."""
import argparse
import asyncio
from pathlib import Path
import ssl

from anp_session import connect, negotiate

DATA = Path(__file__).with_name("live.json").read_bytes()


async def serve(reader, writer):
    try:
        session = await asyncio.wait_for(negotiate(reader, writer, 2, True, responder=True), 5)
        await asyncio.wait_for(session.send(42, DATA), 5)
    finally:
        writer.close()


async def main(args):
    server = args.mode == "serve"
    purpose = ssl.Purpose.CLIENT_AUTH if server else ssl.Purpose.SERVER_AUTH
    context = ssl.create_default_context(purpose, cafile=args.ca)
    context.verify_mode = ssl.CERT_REQUIRED
    context.load_cert_chain(args.cert, args.key)
    if server:
        async with await asyncio.start_server(serve, args.host, args.port, ssl=context) as listener:
            await listener.serve_forever()
    else:
        async with connect(args.host, args.port, context, 2, True) as session:
            data = await asyncio.wait_for(session.receive(42), 5)
            if data != DATA:
                raise ValueError("unexpected demo snapshot")
            print(data.decode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["serve", "read"])
    parser.add_argument("host")
    parser.add_argument("ca")
    parser.add_argument("cert")
    parser.add_argument("key")
    parser.add_argument("--port", type=int, default=9443)
    asyncio.run(main(parser.parse_args()))
