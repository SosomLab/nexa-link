#!/usr/bin/env python3
"""측정 도구 — loopback TCP 메아리 서버와, 왕복 지연 · 처리량을 재는 클라이언트(docs/15 §4 · DR-10).

  netbench.py serve                       빈 포트에 메아리 서버를 띄우고 포트를 한 줄로 찍는다(끝낼 때까지 돈다)
  netbench.py bench <포트> <이름> [옵션]   그 포트로 재고 한 줄로 찍는다:
      <이름> rtt_p50_us=.. rtt_p90_us=.. rtt_p99_us=.. rtt_max_us=.. mbps=.. bytes=.. secs=..
  옵션: --pings N(기본 3000) --ping-bytes N(기본 64) --mib N(기본 128)
  netbench.py flood <포트> <초> [Mbps]     그 시간 동안 큰 덩어리를 계속 보내고 되받는다(부하용 · 출력 없음 ·
                                          Mbps를 주면 그 속도로 고르게 — 없으면 낼 수 있는 만큼)
  netbench.py ping <포트> <이름> [--pings N] [--ping-bytes N]
      왕복 지연만 잰다(부하가 도는 동안의 값을 볼 때): <이름> rtt_p50_us=.. rtt_p90_us=.. rtt_p99_us=.. rtt_max_us=..

메아리 서버는 연결마다 프로세스를 따로 쓴다(되는 OS에서) — 대량 연결과 작은 왕복이 한 인터프리터의
잠금을 두고 다투면 재려는 것(터널)이 아니라 측정 도구가 재어진다.

표준 라이브러리만 쓴다. 127.0.0.1에만 붙고 묶는다.
"""
import socket
import sys
import threading
import time

HOST = '127.0.0.1'


def serve():
    srv = socket.socket()
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind((HOST, 0))
    srv.listen(16)
    print(srv.getsockname()[1], flush=True)

    def echo(conn):
        conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        try:
            while True:
                data = conn.recv(65536)
                if not data:
                    break
                conn.sendall(data)
            conn.shutdown(socket.SHUT_WR)
        except OSError:
            pass
        finally:
            conn.close()

    import os
    import signal
    can_fork = hasattr(os, 'fork')
    if can_fork:
        signal.signal(signal.SIGCHLD, signal.SIG_IGN)  # 끝난 자식을 남기지 않는다
    while True:
        conn, _ = srv.accept()
        if can_fork:
            if os.fork() == 0:
                srv.close()
                echo(conn)
                os._exit(0)
            conn.close()
        else:
            threading.Thread(target=echo, args=(conn,), daemon=True).start()


def recv_exact(sock, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise ConnectionError('closed early')
        buf += chunk
    return buf


def connect(port):
    sock = socket.create_connection((HOST, port), timeout=60)
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return sock


def flood(port, secs, mbps=0):
    """secs초 동안 큰 덩어리를 계속 보내고 되받는다. mbps가 0이 아니면 그 속도로 고르게 보낸다."""
    sock = connect(port)
    chunk = bytes(65536 if mbps == 0 else 8192)
    start = time.perf_counter()
    stop = start + secs
    sent = 0

    def reader():
        try:
            while sock.recv(1 << 20):
                pass
        except OSError:
            pass

    th = threading.Thread(target=reader, daemon=True)
    th.start()
    try:
        while time.perf_counter() < stop:
            sock.sendall(chunk)
            sent += len(chunk)
            if mbps:
                # 지금까지 보낸 양이 목표 속도를 앞서면 그만큼 쉰다.
                ahead = sent * 8 / (mbps * 1e6) - (time.perf_counter() - start)
                if ahead > 0:
                    time.sleep(ahead)
        sock.shutdown(socket.SHUT_WR)
    except OSError:
        pass
    th.join(10)
    sock.close()


def ping(port, name, pings, ping_bytes):
    samples = rtt_samples(port, pings, ping_bytes)

    def pct(p):
        return samples[min(len(samples) - 1, int(len(samples) * p))] // 1000

    print(f'{name} rtt_p50_us={pct(0.50)} rtt_p90_us={pct(0.90)} rtt_p99_us={pct(0.99)} rtt_max_us={samples[-1] // 1000}',
          flush=True)


def rtt_samples(port, pings, ping_bytes):
    sock = connect(port)
    msg = bytes(range(256)) * (ping_bytes // 256 + 1)
    msg = msg[:ping_bytes]
    for _ in range(200):  # 예열
        sock.sendall(msg)
        recv_exact(sock, ping_bytes)
    samples = []
    for _ in range(pings):
        t0 = time.perf_counter_ns()
        sock.sendall(msg)
        back = recv_exact(sock, ping_bytes)
        samples.append(time.perf_counter_ns() - t0)
        if back != msg:
            raise ValueError('echo mismatch')
    sock.close()
    samples.sort()
    return samples


def bench(port, name, pings, ping_bytes, mib):
    # 1) 왕복 지연 — 작은 메시지를 하나씩 주고받는다(입력 사건을 흉내).
    samples = rtt_samples(port, pings, ping_bytes)

    def pct(p):
        return samples[min(len(samples) - 1, int(len(samples) * p))] // 1000

    # 2) 처리량 — 큰 덩어리를 보내면서 동시에 되받는다(화면 갱신을 흉내 · 양방향 부하).
    total = mib * 1024 * 1024
    sock = connect(port)
    chunk = bytes(65536)
    got = [0]

    def reader():
        while True:
            data = sock.recv(1 << 20)
            if not data:
                return
            got[0] += len(data)

    th = threading.Thread(target=reader)
    t0 = time.perf_counter()
    th.start()
    sent = 0
    while sent < total:
        n = min(len(chunk), total - sent)
        sock.sendall(chunk[:n])
        sent += n
    sock.shutdown(socket.SHUT_WR)
    th.join()
    secs = time.perf_counter() - t0
    sock.close()
    if got[0] != total:
        raise ValueError(f'lost bytes: sent {total} got {got[0]}')
    mbps = total * 8 / secs / 1e6
    print(f'{name} rtt_p50_us={pct(0.50)} rtt_p90_us={pct(0.90)} rtt_p99_us={pct(0.99)} rtt_max_us={samples[-1] // 1000} '
          f'mbps={mbps:.0f} bytes={total} secs={secs:.2f}', flush=True)


def main(argv):
    if len(argv) >= 2 and argv[1] == 'serve':
        return serve()
    if len(argv) >= 4 and argv[1] == 'bench':
        opts = {'--pings': 3000, '--ping-bytes': 64, '--mib': 128}
        rest = argv[4:]
        for i in range(0, len(rest), 2):
            if rest[i] not in opts or i + 1 >= len(rest):
                sys.exit(__doc__)
            opts[rest[i]] = int(rest[i + 1])
        return bench(int(argv[2]), argv[3], opts['--pings'], opts['--ping-bytes'], opts['--mib'])
    if len(argv) in (4, 5) and argv[1] == 'flood':
        return flood(int(argv[2]), float(argv[3]), float(argv[4]) if len(argv) == 5 else 0)
    if len(argv) >= 4 and argv[1] == 'ping':
        opts = {'--pings': 3000, '--ping-bytes': 64}
        rest = argv[4:]
        for i in range(0, len(rest), 2):
            if rest[i] not in opts or i + 1 >= len(rest):
                sys.exit(__doc__)
            opts[rest[i]] = int(rest[i + 1])
        return ping(int(argv[2]), argv[3], opts['--pings'], opts['--ping-bytes'])
    sys.exit(__doc__)


if __name__ == '__main__':
    main(sys.argv)
