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

  netbench.py serve-udp                   빈 포트에 UDP 메아리 서버를 띄우고 포트를 한 줄로 찍는다
  netbench.py uping <포트> <이름> [--pings N] [--ping-bytes N] [--gap-ms N] [--burst N]
      UDP 데이터그램을 일정 간격으로 보내고 되받는다(기다리지 않고 보낸다 — 잃은 것은 잃은 대로):
      <이름> sent=.. lost_pct=.. rtt_p50_us=.. rtt_p90_us=.. rtt_p99_us=.. rtt_max_us=..
      --burst N(기본 1) = 간격마다 N개를 한꺼번에 보낸다(화면 한 장이 여러 데이터그램으로 몰려 나가는 모양 —
      송신 대기열이 작으면 여기서 버려진다).
  netbench.py tping <포트> <이름> [--pings N] [--ping-bytes N] [--gap-ms N]
      같은 방식(일정 간격 · 기다리지 않음)을 TCP로 — 앞 메시지가 늦으면 뒤 메시지도 함께 늦는다.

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


def multi(port, name, conns, pings, ping_bytes):
    """연결 conns개가 동시에 작은 왕복을 한다 — 세션 여러 개가 한 터널을 함께 쓸 때의 지연."""
    import threading
    results, errors = [], []

    def one():
        try:
            results.append(rtt_samples(port, pings, ping_bytes))
        except Exception as e:  # 한 연결이라도 실패하면 전체 실패로 알린다
            errors.append(e)

    threads = [threading.Thread(target=one) for _ in range(conns)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    if errors or len(results) != conns:
        raise SystemExit(f'{name}: {len(errors)} of {conns} connections failed: {errors[:1]}')
    samples = sorted(s for r in results for s in r)

    def pct(p):
        return samples[min(len(samples) - 1, int(len(samples) * p))] // 1000

    print(f'{name} conns={conns} rtt_p50_us={pct(0.50)} rtt_p90_us={pct(0.90)} rtt_p99_us={pct(0.99)} rtt_max_us={samples[-1] // 1000}',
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


def roomy(sock):
    """받는 버퍼를 넉넉히 잡는다 — 한꺼번에 몰려온 것을 측정 도구가 버리면 재려는 것(터널)이 아니라 도구가 재어진다."""
    try:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1 << 20)
    except OSError:
        pass
    return sock


def serve_udp():
    sock = roomy(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
    sock.bind((HOST, 0))
    print(sock.getsockname()[1], flush=True)
    errors = 0
    while True:
        # 오류 하나로 끝나지 않는다 — Windows는 앞서 보낸 것이 닿지 않았다는 통지(ICMP)를 다음 받기의
        # 오류(WSAECONNRESET)로 돌려준다. 까닭은 표준 오류에 남긴다(처음 몇 번만).
        try:
            data, addr = sock.recvfrom(65536)
            sock.sendto(data, addr)
        except OSError as e:
            errors += 1
            if errors <= 5:
                print(f'serve-udp: {e!r}', file=sys.stderr, flush=True)


def report_paced(name, sent, rtts, extra=''):
    rtts.sort()

    def pct(p):
        return rtts[min(len(rtts) - 1, int(len(rtts) * p))] // 1000 if rtts else -1

    lost = 100.0 * (sent - len(rtts)) / sent
    print(f'{name} sent={sent} lost_pct={lost:.2f} rtt_p50_us={pct(0.50)} rtt_p90_us={pct(0.90)} '
          f'rtt_p99_us={pct(0.99)} rtt_max_us={rtts[-1] // 1000 if rtts else -1}{extra}', flush=True)


def paced(kind, port, name, pings, ping_bytes, gap_ms, burst=1):
    """일정 간격으로 번호 붙은 메시지를 보내고(답을 기다리지 않는다) 되돌아온 것의 왕복 시간을 잰다.
    burst > 1이면 간격마다 그만큼을 한꺼번에 보낸다."""
    size = max(ping_bytes, 16)
    burst = max(burst, 1)
    if kind == 'udp':
        sock = roomy(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
        sock.connect((HOST, port))
    else:
        sock = connect(port)
    sent_at = {}
    rtts = []
    done = threading.Event()

    def reader():
        buf = bytearray()
        sock.settimeout(0.2)
        while not (done.is_set() and len(rtts) >= len(sent_at)):
            try:
                data = sock.recv(65536)
            except socket.timeout:
                if done.is_set() and time.perf_counter() > deadline[0]:
                    return
                continue
            except OSError as e:
                # UDP는 오류 하나로 그만두지 않는다(Windows는 닿지 않았다는 통지를 받기 오류로 준다) — 까닭을
                # 남기고 계속 받는다. TCP는 연결이 끝난 것이다.
                errors[0] += 1
                if errors[0] <= 5:
                    print(f'{name}: recv {e!r}', file=sys.stderr, flush=True)
                if kind == 'udp' and not (done.is_set() and time.perf_counter() > deadline[0]):
                    continue
                return
            if not data:
                return
            now = time.perf_counter_ns()
            if kind == 'udp':
                frames = [data]
            else:
                buf.extend(data)
                frames = []
                while len(buf) >= size:
                    frames.append(bytes(buf[:size]))
                    del buf[:size]
            for f in frames:
                seq = int.from_bytes(f[:8], 'big')
                if seq in sent_at:
                    rtts.append(now - sent_at[seq])

    deadline = [float('inf')]
    errors = [0]
    send_errors = 0
    th = threading.Thread(target=reader, daemon=True)
    th.start()
    pad = bytes(size - 8)
    start = time.perf_counter()
    # 묶음은 앞 묶음에서 한 간격 뒤에 보낸다 — 늦게 깨어도 밀린 묶음을 몰아 보내지 않는다. 전에는 처음
    # 시각에 맞춰 따라잡느라 느린 기기(macOS arm64 CI 러너 · 150개 중 80개쯤이 한 간격 넘게 늦고 최대
    # 150ms)에서 묶음 둘~넷이 0.2ms 간격으로 잇달아 나가, 터널의 송신 대기열(64 KiB)을 넘는 것이
    # 손실 22~36%로 보였다(T-66 — 터널이 아니라 이 도구가 만든 값). 늦은 정도는 그대로 남긴다.
    late_bursts, late_max, min_gap, last_burst = 0, 0.0, float('inf'), None
    next_at = start
    for seq in range(pings):
        if burst > 1:
            if seq % burst == 0:
                wait = next_at - time.perf_counter()
                if wait > 0:
                    time.sleep(wait)
                now = time.perf_counter()
                late = (now - next_at) * 1000.0
                late_max = max(late_max, late)
                if late > gap_ms:
                    late_bursts += 1
                if last_burst is not None:
                    min_gap = min(min_gap, (now - last_burst) * 1000.0)
                last_burst = now
                next_at = now + gap_ms / 1000.0
        else:
            wait = start + seq * gap_ms / 1000.0 - time.perf_counter()
            if wait > 0:
                time.sleep(wait)
        sent_at[seq] = time.perf_counter_ns()
        try:
            sock.sendall(seq.to_bytes(8, 'big') + pad)
        except OSError as e:
            send_errors += 1
            if send_errors <= 5:
                print(f'{name}: send {e!r}', file=sys.stderr, flush=True)
            if kind != 'udp':
                break
    deadline[0] = time.perf_counter() + (3.0 if kind == 'udp' else 30.0)
    done.set()
    th.join()
    sock.close()
    extra = ''
    if burst > 1:
        gap = min_gap if min_gap != float('inf') else -1.0
        extra = f' late_bursts={late_bursts} late_max_ms={late_max:.1f} min_gap_ms={gap:.1f}'
    report_paced(name, len(sent_at), rtts, extra)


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
    if len(argv) == 2 and argv[1] == 'serve-udp':
        return serve_udp()
    if len(argv) >= 4 and argv[1] in ('uping', 'tping'):
        opts = {'--pings': 1000, '--ping-bytes': 64, '--gap-ms': 10, '--burst': 1}
        rest = argv[4:]
        for i in range(0, len(rest), 2):
            if rest[i] not in opts or i + 1 >= len(rest):
                sys.exit(__doc__)
            opts[rest[i]] = int(rest[i + 1])
        return paced('udp' if argv[1] == 'uping' else 'tcp', int(argv[2]), argv[3],
                     opts['--pings'], opts['--ping-bytes'], opts['--gap-ms'], opts['--burst'])
    if len(argv) in (4, 5) and argv[1] == 'flood':
        return flood(int(argv[2]), float(argv[3]), float(argv[4]) if len(argv) == 5 else 0)
    if len(argv) >= 4 and argv[1] == 'multi':
        opts = {'--conns': 8, '--pings': 500, '--ping-bytes': 64}
        rest = argv[4:]
        for i in range(0, len(rest), 2):
            if rest[i] not in opts or i + 1 >= len(rest):
                sys.exit(__doc__)
            opts[rest[i]] = int(rest[i + 1])
        return multi(int(argv[2]), argv[3], opts['--conns'], opts['--pings'], opts['--ping-bytes'])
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
