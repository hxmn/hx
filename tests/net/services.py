"""What the lab network offers: DNS, an echo server and a web page."""

import asyncio
import resource

SITE = "203.0.113.5"


def dns_answer(query, address):
    """Answers any A question with `address`, anything else with no records."""
    end = query.index(b"\0", 12) + 5
    question = query[12:end]
    is_a = question[-4:-2] == b"\0\x01"
    header = query[:2] + b"\x81\x80\0\x01" + (b"\0\x01" if is_a else b"\0\0") + b"\0" * 4
    record = b"\xc0\x0c\0\x01\0\x01\0\0\0\x05\0\x04" + bytes(map(int, address.split(".")))
    return header + question + (record if is_a else b"")


class Dns(asyncio.DatagramProtocol):
    def __init__(self, address):
        self.address = address

    def connection_made(self, transport):
        self.transport = transport

    def datagram_received(self, data, peer):
        self.transport.sendto(dns_answer(data, self.address), peer)


async def dns_tcp(reader, writer):
    size = int.from_bytes(await reader.readexactly(2), "big")
    answer = dns_answer(await reader.readexactly(size), SITE)
    writer.write(len(answer).to_bytes(2, "big") + answer)
    await writer.drain()
    writer.close()


async def echo(reader, writer):
    try:
        while data := await reader.read(65536):
            writer.write(data)
            await writer.drain()
    except ConnectionError:
        pass
    finally:
        writer.close()


async def web(reader, writer):
    await reader.readuntil(b"\r\n\r\n")
    peer = writer.get_extra_info("peername")[0].encode()
    writer.write(b"HTTP/1.0 200 OK\r\nContent-Length: %d\r\n\r\n%s" % (len(peer), peer))
    await writer.drain()
    writer.close()


async def main():
    resource.setrlimit(resource.RLIMIT_NOFILE, (8192, 8192))
    loop = asyncio.get_running_loop()
    # The server's own resolver knows the site.
    await loop.create_datagram_endpoint(lambda: Dns(SITE), ("127.0.0.53", 53))
    # The router's resolver lies, so its answers can be recognised.
    await loop.create_datagram_endpoint(lambda: Dns("192.0.2.66"), ("192.168.77.1", 53))
    servers = [
        await asyncio.start_server(dns_tcp, "127.0.0.53", 53),
        await asyncio.start_server(echo, SITE, 7000, backlog=1024),
        await asyncio.start_server(web, SITE, 80),
        await asyncio.start_server(web, "203.0.113.1", 80),
        await asyncio.start_server(web, "192.168.77.1", 80),
    ]
    await asyncio.gather(*(server.serve_forever() for server in servers))


asyncio.run(main())
