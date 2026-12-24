#!/usr/bin/env python3
"""망 흉내 — 두 끝점 사이에 끼어 UDP 패킷에 지연 · 손실 · 대역 제한을 건다(docs/15 §4 · DR-10 · R-7).

  netem.py <대상 주소:포트> [--delay-ms N] [--jitter-ms N] [--loss-pct F] [--mbps F] [--queue-ms N] [--mtu N] [--seed N]
      127.0.0.1의 빈 포트에서 받아(그 포트를 한 줄로 찍는다) 대상으로 넘기고, 대상의 답을 되돌린다.
      끝낼 때(SIGTERM · SIGINT) 통계 한 줄을 표준 오류로 찍는다.

  --delay-ms   한 방향 지연(왕복은 두 배)            --jitter-ms  지연에 더하는 0~N의 고른 흔들림
  --loss-pct   한 방향 무작위 손실률(%)              --mbps       한 방향 대역(병목) — 0이면 제한 없음
  --queue-ms   병목 앞 대기열 길이(시간) — 넘치면 버린다(기본 50)
  --mtu        경로 MTU(IP 패킷 크기) — UDP 본문이 N-48(IPv6 40 + UDP 8)보다 큰 패킷은 조용히 버린다.
               0이면 제한 없음. 실제 망의 "큰 패킷만 사라지는" 구간(터널 · PPPoE · 잘못 놓인 방화벽)을 흉내 낸다 —
               ICMP "너무 크다"는 돌려주지 않는다(가장 나쁜 경우 = 검은 구멍).

끝점끼리 이 도구를 건너뛰어 직접 붙지 못하게 하려면 한쪽을 IPv4(127.0.0.1), 다른 쪽을 IPv6(::1)에
묶는다 — 서로의 주소로는 보낼 수 없고 이 도구만 둘을 잇는다(앞 = 127.0.0.1 · 뒤 = 대상의 주소 계열).

표준 라이브러리만 쓴다. loopback에만 묶는다. 인터프리터 속도 때문에 수백 Mbps는 내지 못한다
(망 흉내는 수십 Mbps 이하에서 쓴다 — 그 이상은 이 도구가 병목이 된다).
"""
import asyncio
import random
import signal
import socket
import sys


class Lane:
    """한 방향 — 손실 · 대역(대기열) · 지연을 차례로 건다."""

    def __init__(self, loop, opts, rng):
        self.loop, self.rng = loop, rng
        self.delay = opts['--delay-ms'] / 1000.0
        self.jitter = opts['--jitter-ms'] / 1000.0
        self.loss = opts['--loss-pct'] / 100.0
        self.rate = opts['--mbps'] * 1e6 / 8.0
        self.queue = opts['--queue-ms'] / 1000.0
        self.max_udp = int(opts['--mtu']) - 48 if opts['--mtu'] else 0
        self.free_at = 0.0  # 병목이 다음 패킷을 내보낼 수 있는 시각
        self.passed = self.lost = self.overflow = self.too_big = self.bytes = 0

    def send(self, data, deliver):
        if self.max_udp and len(data) > self.max_udp:
            self.too_big += 1
            return
        if self.loss and self.rng.random() < self.loss:
            self.lost += 1
            return
        now = self.loop.time()
        wait = 0.0
        if self.rate:
            start = max(now, self.free_at)
            if start - now > self.queue:
                self.overflow += 1
                return
            self.free_at = start + len(data) / self.rate
            wait = self.free_at - now
        wait += self.delay + (self.rng.random() * self.jitter if self.jitter else 0.0)
        self.passed += 1
        self.bytes += len(data)
        if wait <= 0:
            deliver(data)
        else:
            self.loop.call_later(wait, deliver, data)


class Front(asyncio.DatagramProtocol):
    def __init__(self, hub):
        self.hub = hub

    def connection_made(self, transport):
        self.hub.front = transport

    def datagram_received(self, data, addr):
        self.hub.client = addr
        self.hub.up.send(data, self.hub.to_target)


class Back(asyncio.DatagramProtocol):
    def __init__(self, hub):
        self.hub = hub

    def connection_made(self, transport):
        self.hub.back = transport

    def datagram_received(self, data, addr):
        self.hub.down.send(data, self.hub.to_client)


class Hub:
    def __init__(self, loop, target, opts):
        rng = random.Random(opts['--seed'])
        self.target, self.client = target, None
        self.front = self.back = None
        self.up, self.down = Lane(loop, opts, rng), Lane(loop, opts, rng)

    def to_target(self, data):
        if self.back is not None:
            self.back.sendto(data, self.target)

    def to_client(self, data):
        if self.front is not None and self.client is not None:
            self.front.sendto(data, self.client)


def parse_target(text):
    host, _, port = text.rpartition(':')
    return host.strip('[]'), int(port)


async def run(target, opts):
    loop = asyncio.get_running_loop()
    hub = Hub(loop, target, opts)
    v6 = ':' in target[0]
    await loop.create_datagram_endpoint(lambda: Front(hub), local_addr=('127.0.0.1', 0))
    await loop.create_datagram_endpoint(
        lambda: Back(hub), local_addr=('::1' if v6 else '127.0.0.1', 0),
        family=socket.AF_INET6 if v6 else socket.AF_INET)
    print(hub.front.get_extra_info('sockname')[1], flush=True)
    stop = asyncio.Event()
    for sig in (signal.SIGTERM, signal.SIGINT):
        loop.add_signal_handler(sig, stop.set)
    await stop.wait()
    for name, lane in (('up', hub.up), ('down', hub.down)):
        print(f'netem {name} passed={lane.passed} bytes={lane.bytes} lost={lane.lost} overflow={lane.overflow} '
              f'too_big={lane.too_big}',
              file=sys.stderr, flush=True)


def main(argv):
    if len(argv) < 2 or argv[1].startswith('-'):
        sys.exit(__doc__)
    opts = {'--delay-ms': 0.0, '--jitter-ms': 0.0, '--loss-pct': 0.0, '--mbps': 0.0, '--queue-ms': 50.0, '--mtu': 0.0, '--seed': 1}
    rest = argv[2:]
    for i in range(0, len(rest), 2):
        if rest[i] not in opts or i + 1 >= len(rest):
            sys.exit(__doc__)
        opts[rest[i]] = int(rest[i + 1]) if rest[i] == '--seed' else float(rest[i + 1])
    asyncio.run(run(parse_target(argv[1]), opts))


if __name__ == '__main__':
    main(sys.argv)
