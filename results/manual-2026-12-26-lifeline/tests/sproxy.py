"""A stand-in for the strict proxy, which Jason builds: it holds every reply until a snapshot covers it.
Usage: sproxy.py <service address>. Clients on port 7701, Lifeline's calls on 7700."""
import asyncio, sys

HOST, PORT = sys.argv[1].split(":"); held = {}; arrived = asyncio.Event(); generation = 0

async def message(reader):
    head = await reader.readuntil(b"\r\n\r\n"); length = 0
    for line in head.split(b"\r\n")[1:]:
        if line.lower().startswith(b"content-length:"): length = int(line.split(b":")[1])
    return head + (await reader.readexactly(length) if length else b"")

async def client(reader, writer):
    up = None; born = generation
    try:
        while True:
            request = await message(reader); now = generation
            if up is None or born != now:
                if up: up[1].close()
                up = await asyncio.wait_for(asyncio.open_connection(HOST, int(PORT)), 2); born = now
            up[1].write(request); reply = await asyncio.wait_for(message(up[0]), 5)
            if generation != now: raise ConnectionError("another copy took over")
            if len(sys.argv) > 2: writer.write(reply); await writer.drain(); continue
            out = asyncio.get_running_loop().create_future(); held[id(out)] = [None, out]; arrived.set()
            if not await out: raise ConnectionError("dropped")
            writer.write(reply); await writer.drain()
    except (OSError, asyncio.TimeoutError, asyncio.IncompleteReadError): pass
    finally:
        writer.close()
        if up: up[1].close()

async def control(reader, writer):
    global generation
    try:
        while True:
            path = (await message(reader)).split(b" ")[1].decode(); answer = b"204 No Content"
            if path == "/v1/waiting":
                while not held: arrived.clear(); await arrived.wait()
                answer = b"200 OK\r\ncontent-length: 0"
            elif path == "/v1/recovered":
                generation += 1
                for _, out in held.values(): out.done() or out.set_result(False)
                held.clear()
            else:
                _, _, _, number, what = path.split("/"); number = int(number)
                if what == "starting":
                    for one in held.values(): one[0] = one[0] or number
                else:
                    for key in [key for key, one in held.items() if one[0] and one[0] <= number]:
                        out = held.pop(key)[1]; out.done() or out.set_result(True)
            writer.write(b"HTTP/1.1 " + answer + b"\r\n\r\n"); await writer.drain()
    except (OSError, asyncio.IncompleteReadError): pass
    finally: writer.close()

async def main():
    await asyncio.start_server(client, "0.0.0.0", 7701); await asyncio.start_server(control, "127.0.0.1", 7700); await asyncio.Event().wait()
asyncio.run(main())
