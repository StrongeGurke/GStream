"""Puts a slow line in front of a local server and writes down what goes over it.

    python scripts/latency.py [--rtt 60] [--mbit 100] [--listen 8110] [--to 8098]

A new connection costs one round trip before anything flows, like TCP. Requests are listed with
their connection, range, time and size; tokens never. `GET /__log` returns the list as JSON and
starts a new one.
"""
import argparse
import asyncio
import json
import re
import time

LOG, START, COUNT = [], time.monotonic(), 0


def now():
    return round((time.monotonic() - START) * 1000)


async def pump(read, write, delay, rate, seen):
    """Delivers everything `delay` later without holding back what follows."""
    queue = asyncio.Queue(64)

    async def deliver():
        free = 0.0
        while (item := await queue.get()) is not None:
            at, data = item
            free = max(free, at + delay) + len(data) / rate
            if (wait := free - time.monotonic()) > 0:
                await asyncio.sleep(wait)
            write.write(data)
            await write.drain()
        write.close()

    task = asyncio.create_task(deliver())
    try:
        while data := await read.read(32768):
            seen(data)
            await queue.put((time.monotonic(), data))
            if task.done():
                break
    except OSError:
        pass
    if not task.done():
        await queue.put(None)
    try:
        await task
    except OSError:
        pass


async def serve(read, write, a):
    global COUNT
    COUNT += 1
    number, last = COUNT, None

    def asked(data):
        nonlocal last
        for m in re.finditer(rb"(GET|POST|HEAD|DELETE) (/\S*) HTTP/1.1\r\n(.*?)\r\n\r\n", data, re.S):
            path = m[2].decode().split("?")[0]
            r = re.search(rb"(?im)^range: *bytes=(\S+)", m[3])
            last = {"at": now(), "connection": number, "what": f"{m[1].decode()} {path}", "bytes": 0}
            if r:
                last["range"] = r[1].decode()
            LOG.append(last)

    def answered(data):
        if last is not None:
            last.setdefault("first", now())
            last["bytes"] += len(data)
            last["last"] = now()

    first = await read.read(32768)
    if first.startswith(b"GET /__log"):
        body = json.dumps(LOG).encode()
        LOG.clear()
        write.write(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: %d\r\n\r\n" % len(body) + body)
        await write.drain()
        return write.close()
    if not first:
        return write.close()
    asked(first)
    await asyncio.sleep(a.rtt / 1000)
    up_read, up_write = await asyncio.open_connection("127.0.0.1", a.to)
    await asyncio.sleep(a.rtt / 2000)
    up_write.write(first)
    rate = a.mbit * 125_000
    await asyncio.gather(
        pump(read, up_write, a.rtt / 2000, rate, asked), pump(up_read, write, a.rtt / 2000, rate, answered)
    )


async def main():
    p = argparse.ArgumentParser()
    p.add_argument("--rtt", type=float, default=60)
    p.add_argument("--mbit", type=float, default=100)
    p.add_argument("--listen", type=int, default=8110)
    p.add_argument("--to", type=int, default=8098)
    a = p.parse_args()
    s = await asyncio.start_server(lambda r, w: serve(r, w, a), "127.0.0.1", a.listen)
    print("ready", flush=True)
    await s.serve_forever()


asyncio.run(main())
