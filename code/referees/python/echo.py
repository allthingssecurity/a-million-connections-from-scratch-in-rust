# Python's echo server, written the way asyncio's documentation writes one
# (streams): a coroutine per phone. On 127.0.0.1 and the port given (2300
# if none). With --uvloop, the same code on uvloop's loop. Chapter 12.
import asyncio
import sys


async def phone(reader, writer):
    while data := await reader.read(65536):
        writer.write(data)
        await writer.drain()
    writer.close()


async def main(port):
    server = await asyncio.start_server(phone, "127.0.0.1", port)
    async with server:
        await server.serve_forever()


port = int(([a for a in sys.argv[1:] if a.isdigit()] or ["2300"])[0])
if "--uvloop" in sys.argv:
    import uvloop

    uvloop.run(main(port))
else:
    asyncio.run(main(port))
