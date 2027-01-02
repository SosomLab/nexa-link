//! 릴레이 구성 통합 시험 — 이 PC에서 시험용 릴레이 서버를 띄우고, 상대를 릴레이 주소만으로 찾아
//! 직접 경로로 옮겨 가는 흐름을 본다. 외부 네트워크를 쓰지 않는다(전부 127.0.0.1).
//!
//! `relay-test` 기능을 켰을 때만 만들어진다:
//! `cargo test -p nlink-iroh --features relay-test --test relay`(scripts/gate.sh full의 relay 단계).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use nlink_core::policy::{DatagramGuard, PathState};
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport,
};
use nlink_iroh::{generate_secret, BindOptions, IrohConnection, IrohTransport, RelayState};
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(60);
/// RDP UDP 패킷(1232) + 흐름 번호(4).
const RDP_DGRAM: usize = 1236;

async fn wait_direct(c: &IrohConnection) {
    let mut st = c.path_state();
    while st != PathState::Direct {
        st = c.path_changed(st).await.unwrap();
    }
}

async fn read_exact(r: &mut impl RecvStream, buf: &mut [u8]) {
    let mut got = 0;
    while got < buf.len() {
        let n = r.read(&mut buf[got..]).await.unwrap();
        assert!(n > 0, "stream ended early");
        got += n;
    }
}

/// 릴레이를 켠 끝점 둘을 만들고, A가 B를 **ID와 릴레이 주소만으로** 찾아 붙는다. 직접 경로까지 기다린다.
async fn pair_via_relay(
    relay: &str,
    guard: DatagramGuard,
) -> (IrohTransport, IrohTransport, IrohConnection, IrohConnection) {
    let t0 = Instant::now();
    let (a, b, ca, cb) = meet_via_relay(relay, guard).await;
    timeout(Duration::from_secs(15), async {
        wait_direct(&ca).await;
        wait_direct(&cb).await;
    })
    .await
    .expect("direct path must come up after meeting through the relay");
    println!("relay: direct path after {:?}", t0.elapsed());
    (a, b, ca, cb)
}

/// 위와 같되 붙자마자 돌려준다 — 직접 경로는 아직 없을 수 있다.
async fn meet_via_relay(
    relay: &str,
    guard: DatagramGuard,
) -> (IrohTransport, IrohTransport, IrohConnection, IrohConnection) {
    meet_bound(
        relay,
        guard,
        vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
    )
    .await
}

/// 위와 같되 묶을 주소를 고른다(둘을 주면 직접 경로가 둘 생길 수 있다).
async fn meet_bound(
    relay: &str,
    guard: DatagramGuard,
    bind_addrs: Vec<SocketAddr>,
) -> (IrohTransport, IrohTransport, IrohConnection, IrohConnection) {
    let opts = BindOptions {
        relay_urls: vec![relay.to_owned()],
        bind_addrs,
        initial_mtu: Some(1280),
        datagram_guard: guard,
        ..BindOptions::default()
    };
    let a = IrohTransport::bind_trusting_test_relay(generate_secret(), opts.clone())
        .await
        .unwrap();
    let b = IrohTransport::bind_trusting_test_relay(generate_secret(), opts)
        .await
        .unwrap();
    // B가 릴레이에 자리를 잡을 때까지(그 전에는 릴레이로 찾을 수 없다).
    let t0 = Instant::now();
    while b.local_addr().relay.is_none() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    println!("relay: home relay ready after {:?}", t0.elapsed());

    let mut hint = PeerAddr::new(b.local_id());
    hint.relay = Some(relay.to_owned());
    assert!(
        hint.direct.is_empty(),
        "the peer's direct address must be unknown"
    );
    let t0 = Instant::now();
    let (ca, cb) = tokio::join!(a.connect(&hint), b.accept());
    let (ca, cb) = (ca.unwrap(), cb.unwrap());
    println!(
        "relay: connected after {:?} (path a={:?} b={:?})",
        t0.elapsed(),
        ca.path_state(),
        cb.path_state()
    );
    (a, b, ca, cb)
}

/// 릴레이로 만나자마자(직접 경로가 생기기 전에) 직접 경로에 묶은 스트림을 열고 머리말만 쓴 뒤 답을
/// 기다려도 멈추지 않는다 — `proxy`가 하는 순서 그대로다. 전에는 머리말이 "막힘" 상태로 버퍼에만
/// 담기고, 직접 경로가 생긴 뒤에도 다음 쓰기가 없어 영영 나가지 않았다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stream_opened_before_the_direct_path_is_not_stranded() {
    timeout(LIMIT, async {
        let (_map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let (a, b, ca, cb) = meet_via_relay(&url.to_string(), DatagramGuard::Strict).await;
        println!("relay: opening at path a={:?}", ca.path_state());
        let asked = async {
            let (mut sa, mut ra) = ca.open_stream().await.unwrap();
            sa.restrict_to_direct().unwrap();
            sa.write_all(b"hello").await.unwrap();
            let mut buf = [0u8; 5];
            read_exact(&mut ra, &mut buf).await;
            buf
        };
        let answered = async {
            let (mut sb, mut rb) = cb.accept_stream().await.unwrap();
            sb.restrict_to_direct().unwrap();
            let mut buf = [0u8; 5];
            read_exact(&mut rb, &mut buf).await;
            sb.write_all(&buf).await.unwrap();
        };
        let (got, ()) = timeout(Duration::from_secs(20), async {
            tokio::join!(asked, answered)
        })
        .await
        .expect("the header was never sent after the direct path came up");
        assert_eq!(&got, b"hello");
        // 머리말은 직접 경로로 갔다(릴레이로 새지 않았다).
        assert_eq!(ca.path_state(), PathState::Direct);
        a.close().await;
        b.close().await;
    })
    .await
    .expect("timed out");
}

/// 머리말을 넘긴 뒤 답을 기다리는 동안 고정한 직접 경로가 닫혀도(다른 직접 경로는 살아 있다) 멈추지 않는다
/// (TODO T-59). iroh는 직접 경로가 둘 이상이면 고르지 않은 것을 곧 닫는다 — 시험 갈고리로 일부러 그 경로에
/// 묶어 여러 번 되풀이한다. 전에는 고정을 쓰기 때만 다시 맞춰, 닫힌 경로에 묶인 머리말이 다음 쓰기가 없어
/// 나가지 않았다(협업 세션 재현: 고정한 경로가 닫힌 8번 중 1번 · 6초 무응답).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stream_survives_its_pinned_direct_path_closing() {
    use std::sync::atomic::{AtomicU8, Ordering};
    // 갈고리가 "고정한 경로가 닫힌 뒤에 바이트를 넘기는" 틈을 일부러 벌린다. 틈이 생긴 회차는 지켜 주는 것이
    // 없으면 멈춘다(협업 세션 실측: 수정 전 60회 중 닫힌 54회 모두 멈춤 · 수정 뒤 60회 모두 정상). 틈이
    // 생기지 않는 회차도 있어 여러 번 돌린다(지킴이를 끄면 20회 중 19회 멈춤 — 협업 세션 실측).
    // 더 돌려 보려면 `NLINK_TEST_ROUNDS`.
    let rounds: usize = std::env::var("NLINK_TEST_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(4);
    let (_map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
    let url = url.to_string();
    nlink_iroh::PIN_UNSELECTED_FOR_TEST.store(true, Ordering::Relaxed);
    for round in 0..rounds {
        let binds = vec![
            SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, 0)),
        ];
        let (a, b, ca, cb) = meet_bound(&url, DatagramGuard::Strict, binds).await;
        // 멈추면 어느 쪽이 어디까지 갔는지 남긴다(T-65 — 느린 것인지 멈춘 것인지 가리려고).
        let (at_a, at_b) = (AtomicU8::new(0), AtomicU8::new(0));
        let asked = async {
            let (mut sa, mut ra) = ca.open_stream().await.unwrap();
            at_a.store(1, Ordering::Relaxed);
            sa.restrict_to_direct().unwrap();
            sa.write_all(b"hello").await.unwrap();
            at_a.store(2, Ordering::Relaxed);
            let mut buf = [0u8; 5];
            // `open_service`가 하듯 답을 기다리는 동안 고정을 지킨다.
            tokio::select! {
                biased;
                () = read_exact(&mut ra, &mut buf) => {}
                () = sa.keep_direct() => unreachable!(),
            }
            at_a.store(3, Ordering::Relaxed);
            sa.finish().await.unwrap();
            buf
        };
        let answered = async {
            let (mut sb, mut rb) = cb.accept_stream().await.unwrap();
            at_b.store(1, Ordering::Relaxed);
            sb.restrict_to_direct().unwrap();
            let mut buf = [0u8; 5];
            read_exact(&mut rb, &mut buf).await;
            at_b.store(2, Ordering::Relaxed);
            sb.write_all(&buf).await.unwrap();
            at_b.store(3, Ordering::Relaxed);
            sb.finish().await.unwrap();
        };
        let started = std::time::Instant::now();
        let both = timeout(Duration::from_secs(10), async {
            tokio::join!(asked, answered)
        })
        .await;
        nlink_iroh::PIN_UNSELECTED_FOR_TEST.store(round + 1 < rounds, Ordering::Relaxed);
        println!("relay: round {round} took {:?}", started.elapsed());
        let (got, ()) = both.unwrap_or_else(|_| {
            // 단계: 0 = 스트림 전 · 1 = 스트림 열림/받음 · 2 = 머리말 씀/읽음 · 3 = 답 읽음/씀.
            panic!(
                "round {round}: the stream was stranded (asking side at step {}, answering side at step {}; \
                 path a={:?} b={:?}; bytes a={:?} b={:?})",
                at_a.load(Ordering::Relaxed),
                at_b.load(Ordering::Relaxed),
                ca.path_state(),
                cb.path_state(),
                ca.path_bytes(),
                cb.path_bytes()
            )
        });
        assert_eq!(&got, b"hello");
        a.close().await;
        b.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn peers_meet_through_relay_then_talk_directly() {
    timeout(LIMIT, async {
        let (_map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let url = url.to_string();

        // 1) 엄격 판정(기본): 스트림은 직접 경로에 묶여 왕복 · 데이터그램은 릴레이 경로가 열려 있는
        //    동안 나가지 않는다(알려진 한계를 시험으로 못박는다 — 풀리면 이 단언이 알려 준다).
        let (a, b, ca, cb) = pair_via_relay(&url, DatagramGuard::Strict).await;
        assert_eq!(ca.peer(), b.local_id());
        assert_eq!(cb.peer(), a.local_id());
        let (mut sa, mut ra) = ca.open_stream().await.unwrap();
        sa.restrict_to_direct().unwrap();
        sa.write_all(b"hello").await.unwrap();
        let (mut sb, mut rb) = cb.accept_stream().await.unwrap();
        sb.restrict_to_direct().unwrap();
        let mut buf = [0u8; 5];
        read_exact(&mut rb, &mut buf).await;
        sb.write_all(&buf).await.unwrap();
        read_exact(&mut ra, &mut buf).await;
        assert_eq!(&buf, b"hello");
                assert_eq!(
            ca.send_datagram(b"dg", true),
            Err(DatagramError::NoDirectPath),
            "strict guard must hold datagrams back while a relay path is open"
        );

        // 1-2) 릴레이를 지나는 양(R-4): 직접 경로에 묶은 스트림으로 양방향 4 MiB씩 보내는 동안
        //      릴레이 경로의 바이트는 (거의) 늘지 않아야 한다.
        const BULK: usize = 4 * 1024 * 1024;
        let before = (ca.path_bytes(), cb.path_bytes());
        println!("relay: bytes after setup a={:?} b={:?}", before.0, before.1);
        let up = vec![0x11_u8; BULK];
        let down = vec![0x22_u8; BULK];
        let t0 = Instant::now();
                // 쓰기와 읽기를 함께 돌린다(둘 다 쓰기만 하면 흐름 제어에 걸려 서로 기다린다).
        let mut got_down = vec![0u8; BULK];
        let mut got_up = vec![0u8; BULK];
        tokio::join!(
            async { sa.write_all(&up).await.unwrap() },
            async { sb.write_all(&down).await.unwrap() },
            read_exact(&mut ra, &mut got_down),
            read_exact(&mut rb, &mut got_up),
        );
        assert!(got_down == down, "downstream bytes differ");
        assert!(got_up == up, "upstream bytes differ");
        let took = t0.elapsed();
        let after = (ca.path_bytes(), cb.path_bytes());
        let relay_during =
            (after.0.relay_sent - before.0.relay_sent) + (after.1.relay_sent - before.1.relay_sent);
        let direct_during = (after.0.direct_sent - before.0.direct_sent)
            + (after.1.direct_sent - before.1.direct_sent);
        println!(
            "relay: bulk 2x{BULK} bytes in {took:?}: direct sent {direct_during} / relay sent {relay_during}"
        );
        assert!(direct_during >= 2 * BULK as u64, "bulk must travel on the direct path");
                // 릴레이 경로에는 전송 중에도 1452바이트 단위의 패킷이 가끔 나간다(실측 0 · 1452 · 2904 ·
        // 4334바이트 — 크기로 보아 경로 MTU 탐침으로 추정). 세션 데이터가 샌다면 MiB 단위가 된다:
        // 상한은 탐침 몇 개(16 KiB = 전송량의 0.2%)로 둔다.
        assert!(
            relay_during < 16 * 1024,
            "session data leaked onto the relay path: {relay_during} bytes"
        );

        // 1-3) 유휴 5초 동안 릴레이로 나가는 양(경로 유지 신호).
        let idle0 = (ca.path_bytes(), cb.path_bytes());
        tokio::time::sleep(Duration::from_secs(5)).await;
        let idle1 = (ca.path_bytes(), cb.path_bytes());
        println!(
            "relay: idle 5s: relay sent a={} b={} / direct sent a={} b={}",
            idle1.0.relay_sent - idle0.0.relay_sent,
            idle1.1.relay_sent - idle0.1.relay_sent,
            idle1.0.direct_sent - idle0.0.direct_sent,
            idle1.1.direct_sent - idle0.1.direct_sent
        );
        a.close().await;
        b.close().await;

        // 2) 선택 경로 판정: 직접 경로가 선택돼 있으면 릴레이 경로가 예비로 열려 있어도 나간다.
        let (a, b, ca, cb) = pair_via_relay(&url, DatagramGuard::Selected).await;
        let t0 = Instant::now();
        while ca.send_datagram(b"first", true) == Err(DatagramError::NoDirectPath) {
            assert!(
                t0.elapsed() < Duration::from_secs(10),
                "direct path never selected"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        println!(
            "relay: selected guard let a datagram out after {:?}",
            t0.elapsed()
        );
        let got = timeout(Duration::from_secs(5), cb.recv_datagram())
            .await
            .expect("datagram did not arrive")
            .unwrap();
        assert_eq!(got, b"first");
        // RDP UDP 크기가 양방향으로 실린다.
        assert!(ca.max_datagram_size().unwrap() >= RDP_DGRAM);
        let big = vec![0xa5_u8; RDP_DGRAM];
        let t0 = Instant::now();
        while cb.send_datagram(&big, true) == Err(DatagramError::NoDirectPath) {
            assert!(
                t0.elapsed() < Duration::from_secs(10),
                "direct path never selected"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let got = timeout(Duration::from_secs(5), ca.recv_datagram())
            .await
            .expect("datagram did not arrive")
            .unwrap();
        assert_eq!(got, big);
        a.close().await;
        b.close().await;
    })
    .await
    .expect("test timed out");
}

/// 릴레이 상태가 "붙는 중"을 벗어날 때까지 기다려 그 상태를 돌려준다.
async fn relay_state(t: &IrohTransport) -> RelayState {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let watch = tokio::spawn(t.watch_relays(move |reports| {
        if let Some(r) = reports.first() {
            let _ = tx.send(r.state.clone());
        }
    }));
    let state = loop {
        match rx.recv().await.expect("watch ended") {
            RelayState::Connecting => {}
            settled => break settled,
        }
    };
    watch.abort();
    state
}

/// 릴레이 상태가 `want`가 될 때까지 기다린다(시간 안에 되지 않으면 마지막으로 본 상태를 돌려준다).
async fn relay_becomes(t: &IrohTransport, want: &RelayState) -> RelayState {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let watch = tokio::spawn(t.watch_relays(move |reports| {
        if let Some(r) = reports.first() {
            let _ = tx.send(r.state.clone());
        }
    }));
    let mut last = RelayState::Connecting;
    let _ = timeout(Duration::from_secs(10), async {
        while let Some(state) = rx.recv().await {
            last = state;
            if last == *want {
                break;
            }
        }
    })
    .await;
    watch.abort();
    last
}

/// 같은 신원 둘이 한 릴레이에 붙으면 먼저 붙은 쪽이 자리를 내준다 — 연결은 붙어 있지만 상대는 그쪽을 릴레이로
/// 찾지 못한다(T-58). 그것이 `Displaced`로 보이고, 나중 것이 떠나면 `Connected`로 돌아온다. 자리 표시는
/// 끝점마다 따로다(한 프로세스의 다른 끝점은 그대로 `Connected`).
///
/// iroh가 로그로만 남기는 신호를 받아 아는 것이라(`src/seat.rs`), iroh를 올려 그 로그의 글이나 span 이름이
/// 바뀌면 이 시험이 먼저 깨진다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_program_with_the_same_identity_displaces_the_first_at_the_relay() {
    timeout(LIMIT, async {
        let (_map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let url = url.to_string();
        let opts = || BindOptions {
            relay_urls: vec![url.clone()],
            bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
            ..BindOptions::default()
        };
        let secret = generate_secret();
        let first = IrohTransport::bind_trusting_test_relay(secret, opts())
            .await
            .unwrap();
        let other = IrohTransport::bind_trusting_test_relay(generate_secret(), opts())
            .await
            .unwrap();
        assert_eq!(relay_state(&first).await, RelayState::Connected);
        assert_eq!(relay_state(&other).await, RelayState::Connected);

        // 같은 신원으로 하나 더 붙는다(같은 설정 폴더로 `expose`와 `connect`를 함께 켠 것과 같다).
        let second = IrohTransport::bind_trusting_test_relay(secret, opts())
            .await
            .unwrap();
        assert_eq!(relay_state(&second).await, RelayState::Connected);
        assert_eq!(
            relay_becomes(&first, &RelayState::Displaced).await,
            RelayState::Displaced,
            "the first program must learn that it lost its relay seat"
        );
        assert_eq!(first.relays()[0].state, RelayState::Displaced);
        // 나중에 붙은 쪽과 다른 신원의 끝점은 그대로다.
        assert_eq!(second.relays()[0].state, RelayState::Connected);
        assert_eq!(other.relays()[0].state, RelayState::Connected);

        // 나중 것이 떠나면 자리가 돌아온다.
        second.close().await;
        assert_eq!(
            relay_becomes(&first, &RelayState::Connected).await,
            RelayState::Connected,
            "the seat must come back when the other program ends"
        );
        assert_eq!(other.relays()[0].state, RelayState::Connected);
        first.close().await;
        other.close().await;
    })
    .await
    .expect("relay seat test timed out");
}

/// 닫았다가 **같은 포트로 다시 띄울** 릴레이의 포트 — OS가 임시로 내주는 범위(Linux 32768~ · macOS/Windows
/// 49152~) **밖에서** 고른다. 0으로 받은 포트는 닫는 순간 같은 범위에서 포트를 받는 다른 시험의 릴레이가 가져갈
/// 수 있다 — 그러면 끝점이 그 릴레이에 곧바로 붙어 "릴레이가 사라짐"이 보이지 않는다(한꺼번에 900개를 띄우면
/// 18번 그랬다). T-95의 까닭 전부는 아니었다 — 함께 도는 시험이 없어도 걸렸고, 그것은 닫기 전에 릴레이가
/// 연결을 등록하기를 기다리지 않은 탓이다(그 시험의 주석). 이 고르기는 해롭지 않아 둔다.
///
/// 시도 번호는 프로세스에 하나뿐인 셈에서 받는다 — 한 프로세스가 여러 스레드로 함께 부르면(측정 시험) 씨앗이
/// pid뿐일 때 모두 같은 순서로 훑어 같은 포트를 받는다(bind로 확인한 뒤 곧바로 놓으므로). 7919는 10000과
/// 서로소라 만 번까지 같은 포트가 다시 나오지 않는다.
fn port_nobody_else_gets() -> u16 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let seed = u64::from(std::process::id());
    (0..200)
        .map(|_| NEXT.fetch_add(1, Ordering::Relaxed))
        .map(|n| 20_000 + u16::try_from((seed * 31 + n * 7919) % 10_000).unwrap())
        .find(|port| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok())
        .expect("a free port outside the ephemeral range")
}

/// 평문 loopback 릴레이를 주어진 포트에 띄운다(0 = 아무 포트). 포트가 아직 풀리지 않았으면 잠깐 다시 해 본다.
async fn plain_relay(port: u16) -> (iroh_relay::server::Server, u16) {
    use iroh_relay::server::{RelayConfig, RelayUrls, Server, ServerConfig};
    let mut tries = 0;
    let listener = loop {
        match std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            Ok(listener) => break listener,
            Err(e) if tries < 200 => {
                tries += 1;
                let _ = e;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => panic!("relay port {port}: {e}"),
        }
    };
    let mut relay = RelayConfig::from_http_listener(listener).unwrap();
    let addr = relay.http_bind_addr;
    relay.relay_urls = Some(RelayUrls::new([format!("http://{addr}").parse().unwrap()]).unwrap());
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    (Server::spawn(config).await.unwrap(), addr.port())
}

/// 망이 달라진 것을 지켜보는 쪽(`watch_net`)이 릴레이가 끊겼다가 다시 붙는 것을 알린다 — 다시 걸기를
/// 기다리는 고리가 기다림을 끝낼 신호(`connect.redial_on_change`). 릴레이를 닫았다가 **같은 포트로** 다시 띄운다.
/// loopback 주소만 있어 주소 쪽 신호는 없고(쓸 만한 IP가 아니다), 릴레이 쪽 신호만 본다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_net_watch_reports_a_relay_that_went_away_and_came_back() {
    use nlink_core::redial::{worth_redialing, NetView};
    // 단계마다 제한 시간과 이름을 따로 둔다 — 한 번(2027-01-01 full 게이트) 전체 제한 60초에 걸렸는데 어디서
    // 멈췄는지 알 수 없었다(T-95). 릴레이에 다시 붙는 대기는 iroh가 최대 16초까지 늘린다.
    const STAGE: Duration = Duration::from_secs(30);
    async fn stage<T>(name: &str, work: impl std::future::Future<Output = T>) -> T {
        match timeout(STAGE, work).await {
            Ok(value) => value,
            Err(_) => panic!("net watch test: '{name}' did not finish in {STAGE:?}"),
        }
    }
    // 조건이 될 때까지 받은 것을 넘긴다(고정 시간에 기대지 않는다) — 마지막으로 본 것을 돌려준다.
    // 제한 시간에 걸리면 그때까지 본 것을 찍는다.
    async fn until(
        name: &str,
        views: &mut tokio::sync::mpsc::UnboundedReceiver<NetView>,
        relay_up: bool,
    ) -> Result<NetView, String> {
        let mut seen: Vec<NetView> = Vec::new();
        let found = timeout(STAGE, async {
            loop {
                let view = views.recv().await.expect("the watch ended");
                seen.push(view.clone());
                if view.relay_up == relay_up {
                    return view;
                }
            }
        })
        .await;
        match found {
            Ok(view) => Ok(view),
            Err(_) => Err(format!(
                "net watch test: '{name}' saw no view with relay_up={relay_up} in {STAGE:?}; seen = {seen:?}"
            )),
        }
    }

    let port = port_nobody_else_gets();
    let (server, port) = stage("start the relay", plain_relay(port)).await;
    let opts = BindOptions {
        relay_urls: vec![format!("http://127.0.0.1:{port}")],
        relay_quic_port: Some(0),
        bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        ..BindOptions::default()
    };
    let t = stage("bind", IrohTransport::bind(generate_secret(), opts))
        .await
        .unwrap();
    let (tx, mut views) = tokio::sync::mpsc::unbounded_channel::<NetView>();
    let watch = tokio::spawn(t.watch_net(move |view| {
        let _ = tx.send(view.clone());
    }));
    let up = until("first connect to the relay", &mut views, true)
        .await
        .unwrap_or_else(|why| panic!("{why}; relays now = {:?}", t.relays()));
    assert!(
        up.ips.iter().all(std::net::IpAddr::is_loopback),
        "bound to loopback only: {up:?}"
    );

    // 끝점이 붙었다고 본 것과 릴레이가 그 연결을 **목록에 올린 것** 사이에 틈이 있다(iroh-relay 1.7.0: 됐다고
    // 답한 뒤에 등록하고, 닫을 때는 그 순간 목록에 있는 연결만 끊는다 · 연결은 따로 띄운 작업에서 돌아 닫기가
    // 거두지도 못한다). 그 틈에 닫으면 닫힌 서버에 연결이 살아남아 "사라짐"이 영영 보이지 않는다(T-95).
    // 등록 바로 곁에서 오르는 accepts를 기다린 뒤 조금 더 쉬고 닫는다.
    stage("the relay registers the client", async {
        while server.metrics().server.accepts.get() < 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    })
    .await;
    stage("shut the relay down", server.shutdown())
        .await
        .unwrap();
    let down = until("see the relay gone", &mut views, false)
        .await
        .unwrap_or_else(|why| panic!("{why}; relays now = {:?}", t.relays()));
    assert!(
        !worth_redialing(&up, &down),
        "losing the relay is no reason to dial"
    );

    let (again, same) = stage("start the relay again on the same port", plain_relay(port)).await;
    assert_eq!(same, port);
    let back = until("see the relay back", &mut views, true)
        .await
        .unwrap_or_else(|why| panic!("{why}; relays now = {:?}", t.relays()));
    assert!(
        worth_redialing(&down, &back),
        "the relay came back: {down:?} -> {back:?}"
    );

    watch.abort();
    stage("close the endpoint", t.close()).await;
    stage("shut the second relay down", again.shutdown())
        .await
        .unwrap();
}

/// 토큰을 가진 쪽만 받는 릴레이(시험용 접근 제어).
#[derive(Debug)]
struct TokenOnly(&'static str);

impl iroh_relay::server::AccessControl for TokenOnly {
    async fn on_connect(
        &self,
        request: &iroh_relay::server::ClientRequest,
    ) -> iroh_relay::server::Access {
        if request.auth_token().as_deref() == Some(self.0) {
            iroh_relay::server::Access::Allow
        } else {
            iroh_relay::server::Access::Deny { reason: None }
        }
    }
}

/// 토큰을 요구하는 릴레이: 토큰을 준 둘은 만나고, 토큰이 없거나 틀린 쪽은 릴레이로 상대를 찾지 못한다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn relay_token_admits_holders_and_keeps_others_out() {
    timeout(LIMIT, async {
        let (_map, url, _server) = iroh::test_utils::run_relay_server_with_access(
            false,
            std::sync::Arc::new(TokenOnly("good-token")),
        )
        .await
        .unwrap();
        let url = url.to_string();
        let opts = |token: Option<&str>| BindOptions {
            relay_urls: vec![url.clone()],
            relay_token: token.map(str::to_owned),
            bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
            ..BindOptions::default()
        };
        let bind = |token| IrohTransport::bind_trusting_test_relay(generate_secret(), opts(token));
        let b = bind(Some("good-token")).await.unwrap();
        while b.local_addr().relay.is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut hint = PeerAddr::new(b.local_id());
        hint.relay = Some(url.clone());

        // 토큰이 없거나 틀리면: 릴레이가 받아 주지 않아 상대에게 닿지 못한다.
        for token in [None, Some("wrong-token")] {
            let outsider = bind(token).await.unwrap();
            let got = timeout(Duration::from_secs(6), outsider.connect(&hint)).await;
            assert!(
                !matches!(got, Ok(Ok(_))),
                "token {token:?} must not reach the peer through the relay"
            );
            // 릴레이가 거절했다는 것이 상태로 보인다 — `expose` · `connect`의 경고가 이 신호를 쓴다.
            // (홈 릴레이 주소는 거절돼도 나오므로 신호가 못 된다.)
            assert!(
                matches!(relay_state(&outsider).await, RelayState::Denied(_)),
                "token {token:?}: the relay's refusal must be reported"
            );
            outsider.close().await;
        }

        assert_eq!(relay_state(&b).await, RelayState::Connected);

        // 토큰이 맞으면 만난다.
        let a = bind(Some("good-token")).await.unwrap();
        let (ca, cb) = tokio::join!(a.connect(&hint), b.accept());
        assert_eq!(ca.unwrap().peer(), b.local_id());
        assert_eq!(cb.unwrap().peer(), a.local_id());
        a.close().await;
        b.close().await;
    })
    .await
    .expect("relay token test timed out");
}

/// "릴레이만 되는 망"을 한 PC에서 만든다: 한쪽은 IPv4 loopback에만, 다른 쪽은 IPv6 loopback에만 묶는다.
/// 릴레이(TCP)로는 만나지만 두 끝점이 서로에게 UDP를 보낼 주소 계열이 겹치지 않아 직접 경로가 생길 수 없다 —
/// 방화벽이나 관리자 권한 없이 "UDP가 막혔거나 NAT를 못 뚫는" 상황과 같은 결과를 낸다.
///
/// 보는 것: 연결은 맺어지고 경로는 끝까지 `RelayOnly`다 · 그 관측값으로 진단하면 원인은 "뚫기 실패" 하나다
/// (`connect` · `proxy`가 direct-only에서 끊으며 내는 안내의 근거).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relay_only_network_stays_on_the_relay_and_is_diagnosed_as_punch_failure() {
    use nlink_core::diag::{diagnose, Cause, NetFacts, RelayLink};
    timeout(LIMIT, async {
        let (_map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let url = url.to_string();
        let opts = |bind: SocketAddr| BindOptions {
            relay_urls: vec![url.clone()],
            bind_addrs: vec![bind],
            ..BindOptions::default()
        };
        let a = IrohTransport::bind_trusting_test_relay(
            generate_secret(),
            opts(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
        )
        .await
        .unwrap();
        // IPv6 loopback이 없는 기기에서는 이 구성을 만들 수 없다 — 건너뛰고 통과로 보이게 하지 않고 실패한다
        // (통과한 시험의 출력은 게이트 로그에 남지 않는다 · 이 시험은 개발 PC의 게이트에서만 돈다).
        let b = IrohTransport::bind_trusting_test_relay(
            generate_secret(),
            opts(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))),
        )
        .await
        .expect("this test needs an IPv6 loopback address (::1)");
        while b.local_addr().relay.is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut hint = PeerAddr::new(b.local_id());
        hint.relay = Some(url.clone());
        let (ca, cb) = tokio::join!(a.connect(&hint), b.accept());
        let (ca, cb) = (ca.unwrap(), cb.unwrap());
        assert_eq!(ca.path_state(), PathState::RelayOnly);

        // 뚫기를 시도할 시간을 준다 — 그래도 직접 경로는 생기지 않는다(양쪽 모두).
        let came_up = timeout(Duration::from_secs(5), async {
            tokio::select! {
                () = wait_direct(&ca) => {}
                () = wait_direct(&cb) => {}
            }
        })
        .await;
        assert!(came_up.is_err(), "a direct path must be impossible here");
        assert_eq!(ca.path_state(), PathState::RelayOnly);
        assert_eq!(cb.path_state(), PathState::RelayOnly);
        println!("relay: relay-only network held for 5s (a and b both RelayOnly)");

        // 이 관측값이면 원인은 "뚫기 실패" 하나 — 릴레이 상태나 주소를 더 보지 않는다.
        let facts = NetFacts {
            path: ca.path_state(),
            relay: Some(RelayLink::Connected),
            peer_addrs_known: false,
            local_routable: false,
        };
        assert_eq!(diagnose(&facts), vec![Cause::PunchFailed]);

        ca.close("done");
        cb.close("done");
        a.close().await;
        b.close().await;
    })
    .await
    .expect("relay-only test timed out");
}

/// 되걸기의 전송 조각: 끝점에서 뽑은 일회용 끝점은 **다른 신원 · 새 소켓**으로 같은 릴레이에 붙고,
/// 원래 끝점의 릴레이 자리를 빼앗지 않은 채 상대를 ID와 릴레이 주소만으로 찾아 직접 경로까지 간다.
/// 받는 쪽에서는 그 연결의 상대가 일회용 ID로 보인다(누구의 것인지는 먼저 받은 답으로만 안다).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_ephemeral_endpoint_dials_through_the_relay_under_its_own_identity() {
    timeout(LIMIT, async {
        let (_map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let url = url.to_string();
        let (a, b, ca, cb) = meet_via_relay(&url, DatagramGuard::default()).await;

        let eph = b.ephemeral().await.unwrap();
        assert_ne!(eph.local_id(), b.local_id(), "a fresh identity");
        assert_ne!(
            eph.local_addr().direct,
            b.local_addr().direct,
            "a fresh socket"
        );

        let mut hint = PeerAddr::new(a.local_id());
        hint.relay = Some(url.clone());
        let (back, got) = tokio::join!(eph.connect(&hint), a.accept());
        let (back, got) = (back.unwrap(), got.unwrap());
        assert_eq!(got.peer(), eph.local_id());
        assert_eq!(back.peer(), a.local_id());
        timeout(Duration::from_secs(15), async {
            wait_direct(&back).await;
            wait_direct(&got).await;
        })
        .await
        .expect("the dialed-back connection must reach a direct path");

        // 원래 연결과 원래 끝점의 릴레이 자리는 그대로다.
        assert!(b.local_addr().relay.is_some());
        let (mut s, mut r) = ca.open_stream().await.unwrap();
        s.write_all(b"still here").await.unwrap();
        let (_s2, mut r2) = cb.accept_stream().await.unwrap();
        let mut buf = [0u8; 10];
        read_exact(&mut r2, &mut buf).await;
        assert_eq!(&buf, b"still here");
        let _ = &mut r;

        // 원래 끝점을 닫으면 거기서 뽑은 일회용 끝점도 닫힌다 — 되건 세션을 맡은 쪽이 제 끝점을 닫지 못하고
        // 멈춰도 상대가 곧바로 안다(유휴 시간 초과까지 기다리지 않는다).
        b.close().await;
        timeout(Duration::from_secs(5), async {
            let mut st = got.path_state();
            while let Ok(next) = got.path_changed(st).await {
                st = next;
            }
        })
        .await
        .expect("closing the endpoint must close its one-off endpoints too");
        drop((back, eph, ca, cb));
        a.close().await;
    })
    .await
    .expect("ephemeral endpoint test timed out");
}

/// 릴레이의 주소 발견 포트를 맞추면(또는 묻지 않으면) 릴레이에 곧바로 붙는다 — 기본 포트(7842)로 묻는데
/// 답이 없으면 약 3초를 기다린 뒤에야 붙는다(`net.relay_quic_port`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn joining_a_relay_is_quick_when_the_discovery_port_matches_or_is_off() {
    timeout(LIMIT, async {
        let (_map, url, server) = iroh::test_utils::run_relay_server().await.unwrap();
        let qad = server
            .quic_addr()
            .expect("the test relay answers address discovery")
            .port();
        let join = |port: Option<u16>| {
            let url = url.to_string();
            async move {
                let opts = BindOptions {
                    relay_urls: vec![url],
                    relay_quic_port: port,
                    bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
                    ..BindOptions::default()
                };
                let t = IrohTransport::bind_trusting_test_relay(generate_secret(), opts)
                    .await
                    .unwrap();
                let t0 = Instant::now();
                while t.local_addr().relay.is_none() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                let took = t0.elapsed();
                t.close().await;
                took
            }
        };
        let matched = join(Some(qad)).await;
        let off = join(Some(0)).await;
        let default = join(None).await;
        println!("relay: join matched={matched:?} off={off:?} default(7842)={default:?}");
        // 기본 포트의 3초는 라이브러리의 상수라 단정하지 않는다 — 맞추거나 끄면 그 기다림이 없다는 것만 본다.
        assert!(
            matched < Duration::from_millis(1500),
            "matched port: {matched:?}"
        );
        assert!(off < Duration::from_millis(1500), "discovery off: {off:?}");
    })
    .await
    .expect("relay join test timed out");
}

/// 실제 실행 파일을 띄워 표준 출력과 표준 오류를 줄 단위로 한데 모은다(`two_real_programs_…` 시험용).
struct Program {
    child: std::process::Child,
    lines: std::sync::mpsc::Receiver<(Instant, String)>,
    seen: Vec<String>,
    /// `seen`의 줄마다 그 줄을 받은 때(읽는 스레드가 찍는다 — 기다리지 않는 동안 나온 줄도 제때).
    at: Vec<Instant>,
}

impl Program {
    fn spawn(bin: &str, args: &[&str]) -> Self {
        use std::io::BufRead;
        use std::process::Stdio;
        let mut child = std::process::Command::new(bin)
            .args(args)
            .env_remove("NLINK_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn nexa-link");
        let (tx, lines) = std::sync::mpsc::channel();
        let pump = |from: Box<dyn std::io::Read + Send>,
                    tx: std::sync::mpsc::Sender<(Instant, String)>| {
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(from).lines().map_while(Result::ok) {
                    if tx.send((Instant::now(), line)).is_err() {
                        break;
                    }
                }
            });
        };
        pump(Box::new(child.stdout.take().expect("stdout")), tx.clone());
        pump(Box::new(child.stderr.take().expect("stderr")), tx);
        Self {
            child,
            lines,
            seen: Vec::new(),
            at: Vec::new(),
        }
    }

    /// `needle`이 든 줄이 나올 때까지 기다린다. 안 나오면 그때까지 본 줄과 함께 실패한다.
    fn wait_line(&mut self, needle: &str, limit: Duration) {
        let until = Instant::now() + limit;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let Ok((at, line)) = self.lines.recv_timeout(left) else {
                panic!("no line with '{needle}'; saw {:?}", self.seen);
            };
            let hit = line.contains(needle);
            self.seen.push(line);
            self.at.push(at);
            if hit {
                return;
            }
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // 실패하면 이 프로그램이 낸 줄을 모두 보인다 — 기다리던 쪽이 아닌 상대의 출력에 까닭이 있을 때가 많다.
        if std::thread::panicking() {
            self.seen
                .extend(self.lines.try_iter().map(|(_, line)| line));
            eprintln!("program output: {:#?}", self.seen);
        }
    }
}

/// 실제 `nexa-link` 실행 파일 둘 + 평문 loopback 릴레이로 "릴레이만 되는 망"을 만든다(TODO T-52 · journal §75).
/// 단위 시험과 메모리 전송 시험은 통과했지만 이 구성에서만 드러난 결함이 있었다 — 누가 먼저 포기하든
/// **양쪽 모두** 까닭(`cause:` 줄)을 내는지를 실행 파일로 본다:
///
/// 1. 제공 측이 먼저 포기(기다림 2초 대 8초) → `connect`는 상대가 닫은 사유로 까닭을 낸다.
/// 2. 접속 측이 먼저 포기(8초 대 2초) → `expose`는 상대가 닫은 사유로 까닭을 낸다(`connect` · `proxy` 둘 다).
///
/// 3. 되는 길 — 직접 경로가 생길 수 있게 묶으면 `proxy`가 서비스까지 닿고 성공으로 끝난다.
///
/// 실행 파일은 자체 서명 인증서를 받지 않으므로 릴레이는 평문(loopback에서만 허용되는 구성)이다.
/// 게이트가 `NLINK_BIN`에 실행 파일 경로를 주고 `--ignored`로 부른다 — 경로 없이 부르면 실패한다.
#[test]
#[ignore = "needs NLINK_BIN (scripts/gate.sh full runs it)"]
fn two_real_programs_say_why_on_a_relay_only_network_and_work_when_a_direct_path_exists() {
    use iroh_relay::server::{RelayConfig, RelayUrls, Server, ServerConfig};
    const PUNCH: &str = "cause: the peer was found through the relay but no direct path";
    const SERVE: &str = "cause: a device connected but no direct path";
    const STEP: Duration = Duration::from_secs(40);

    let bin = std::env::var("NLINK_BIN").expect("set NLINK_BIN to the nexa-link program");
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (server, url) = rt.block_on(async {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut relay = RelayConfig::from_http_listener(listener).unwrap();
        let url = format!("http://{}", relay.http_bind_addr);
        relay.relay_urls = Some(RelayUrls::new([url.parse().unwrap()]).unwrap());
        let mut config = ServerConfig::default();
        config.relay = Some(relay);
        (Server::spawn(config).await.unwrap(), url)
    });

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("two-programs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = |name: &str| root.join(name).to_str().expect("utf-8 path").to_owned();
    let id = |home: &str| {
        let out = std::process::Command::new(&bin)
            .args(["id", "--home", home])
            .env_remove("NLINK_HOME")
            .output()
            .expect("run id");
        assert!(out.status.success(), "id failed: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    // 되걸기(초). 1~3은 끈다(켜도 일회용 끝점이 제공 측과 같은 IPv4 주소에 묶여 닿지 못하지만, 보는 것을 하나로 둔다).
    // 4부터는 켜고 일회용 끝점을 접속 측과 같은 계열(IPv6)에 묶는다(`net.dial_back_bind`).
    let dial_back = std::cell::Cell::new(0u32);
    let settings = |home: &str, wait: u32| {
        // 다시 잇기를 끈다 — 첫 시도에서 까닭이 빠져도 다음 시도가 가려 주지 않게(시도는 한 번뿐).
        let text = format!(
            "net.relay={url}\nnet.relay_quic_port=0\npath.direct_wait_secs={wait}\nconnect.reconnect_max_secs=0\npath.dial_back_secs={}\n{}",
            dial_back.get(),
            if dial_back.get() > 0 {
                "net.dial_back_bind=[::1]:0\n"
            } else {
                ""
            }
        );
        std::fs::write(std::path::Path::new(home).join("settings.conf"), text).unwrap();
    };
    let (serving, asking) = (home("serving"), home("asking"));
    let (serving_id, asking_id) = (id(&serving), id(&asking));
    // 서비스 포트는 닿을 필요가 없다 — 직접 경로가 없어 스트림을 열기 전에 끝난다.
    let allow = format!("{asking_id}=tcp:9");
    let expose = |wait: u32| {
        settings(&serving, wait);
        let mut p = Program::spawn(
            &bin,
            &[
                "expose",
                "--allow",
                &allow,
                "--home",
                &serving,
                "--bind",
                "127.0.0.1:0",
            ],
        );
        // 릴레이에 붙은 뒤에야 접속 측이 찾을 수 있다 — 접속 측은 한 번만 시도하므로 여기서 기다린다.
        p.seen.push(format!("(expose wait={wait})"));
        p.wait_line("relay ready", STEP);
        p
    };
    let ask = |verb: &str, wait: u32| {
        settings(&asking, wait);
        let mut args = vec![verb, serving_id.as_str(), "tcp:9", "--home", &asking];
        args.extend(["--bind", "[::1]:0"]);
        if verb == "connect" {
            args.extend(["--port", "0"]);
        }
        Program::spawn(&bin, &args)
    };

    // 1. 제공 측이 먼저 포기한다.
    let mut e = expose(2);
    let mut c = ask("connect", 8);
    e.wait_line(SERVE, STEP);
    c.wait_line(PUNCH, STEP);
    drop((c, e));

    // 2. 접속 측이 먼저 포기한다 — connect, 이어서 proxy.
    let mut e = expose(8);
    let mut c = ask("connect", 2);
    c.wait_line(PUNCH, STEP);
    e.wait_line(SERVE, STEP);
    drop(c);
    let mut p = ask("proxy", 2);
    p.wait_line(PUNCH, STEP);
    e.wait_line(SERVE, STEP);
    drop((p, e));

    // 3. 되는 길: 둘 다 같은 loopback 주소 계열에 묶으면 릴레이로 만난 뒤 직접 경로가 생긴다 — `proxy`가
    //    서비스(에코)까지 닿아 보낸 줄을 돌려받고, 입력이 닫히면 성공으로 끝난다. 위 둘은 실패하는 길만
    //    봐서, 릴레이로 만난 `proxy`가 직접 경로가 생긴 뒤에도 멈추던 결함(e7f1fc1)을 잡지 못했다.
    let echo = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let service = format!("tcp:{}", echo.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for peer in echo.incoming().map_while(Result::ok) {
            std::thread::spawn(move || {
                let mut back = peer.try_clone().expect("clone");
                let _ = std::io::copy(&mut &peer, &mut back);
            });
        }
    });
    let allow = format!("{asking_id}={service}");
    let through = |ask_bind: &str, dialed: bool, stop: bool| {
        settings(&serving, 8);
        settings(&asking, 8);
        let mut e = Program::spawn(
            &bin,
            &[
                "expose",
                "--allow",
                &allow,
                "--home",
                &serving,
                "--bind",
                "127.0.0.1:0",
            ],
        );
        e.wait_line("relay ready", STEP);
        let mut p = Program::spawn(
            &bin,
            &[
                "proxy",
                serving_id.as_str(),
                &service,
                "--home",
                &asking,
                "--bind",
                ask_bind,
            ],
        );
        let input = {
            use std::io::Write as _;
            let mut input = p.child.stdin.take().expect("stdin");
            input.write_all(b"ping through the tunnel\n").unwrap();
            input.flush().unwrap();
            if dialed {
                p.wait_line("dial-back from", STEP);
            }
            p.wait_line("ping through the tunnel", Duration::from_secs(20));
            input
        };
        if stop {
            // 세션이 열린 채 제공 측을 멈춘다 — 접속 측이 곧바로 알아야 한다(아래 10초 안에 끝난다 ·
            // 되건 세션의 끝점이 닫히지 않으면 유휴 시간 초과인 25초가 걸렸다).
            let out = std::process::Command::new(&bin)
                .args(["stop", "--home", &serving])
                .env_remove("NLINK_HOME")
                .output()
                .expect("run stop");
            assert!(out.status.success(), "stop failed: {out:?}");
        } else {
            // 입력을 닫으면 깨끗이 끝난다.
            drop(input);
        }
        let until = Instant::now() + Duration::from_secs(if stop { 10 } else { 20 });
        let status = loop {
            if let Some(status) = p.child.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < until,
                "proxy did not end; saw {:?}",
                p.seen
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(
            status.success(),
            !stop,
            "proxy ended with {status}; saw {:?}",
            p.seen
        );
        if dialed {
            e.wait_line("dial-back to", STEP);
        }
        // 세션의 끝은 제공 측 기록에 남는다 — 세션이 열린 채 멈췄을 때도(전에는 그 줄이 빠졌다).
        e.wait_line("stream peer=", Duration::from_secs(10));
        assert_eq!(
            p.seen.iter().any(|l| l.contains("dial-back")),
            dialed,
            "saw {:?}",
            p.seen
        );
    };
    through("127.0.0.1:0", false, false);

    // 4. 되걸기: 1 · 2와 같은 "릴레이만 되는" 구성(제공 측 IPv4 · 접속 측 IPv6)인데 되걸기를 켠다 —
    //    제공 측이 새 소켓의 일회용 끝점으로 접속 측에 걸어 직접 경로가 생기고, `proxy`가 서비스까지 닿는다.
    //    (실제 망에서 겨냥하는 것은 "받은 쪽이 먼저 보내야 열리는 NAT"다 · 여기서는 흐름이 실행 파일로 도는지를 본다.)
    dial_back.set(1);
    through("[::1]:0", true, false);

    // 5. 되건 세션이 열린 채 제공 측을 멈추면 접속 측도 곧 끝난다.
    through("[::1]:0", true, true);

    // 6. 링크: 접속 측도 `expose`로 떠 있고(받는 고리가 돈다) 그 에이전트에게 나가는 접속을 맡긴다(`link`).
    //    같은 "릴레이만 되는" 구성이라 되걸기로 열린다 — 되걸려 온 연결을 받는 고리가 링크에 넘겨줘야 한다.
    {
        use std::io::{Read as _, Write as _};
        settings(&serving, 8);
        settings(&asking, 8);
        let mut e = Program::spawn(
            &bin,
            &[
                "expose",
                "--allow",
                &allow,
                "--home",
                &serving,
                "--bind",
                "127.0.0.1:0",
            ],
        );
        e.wait_line("relay ready", STEP);
        let mut a = Program::spawn(&bin, &["expose", "--home", &asking, "--bind", "[::1]:0"]);
        a.wait_line("relay ready", STEP);
        let run = |args: &[&str]| {
            let out = std::process::Command::new(&bin)
                .args(args)
                .args(["--home", &asking])
                .env_remove("NLINK_HOME")
                .output()
                .expect("run nexa-link");
            assert!(out.status.success(), "{args:?} failed: {out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        let made = run(&["link", serving_id.as_str(), &service, "--port", "0"]);
        let local = made
            .split_whitespace()
            .nth(3)
            .expect("local address")
            .to_owned();
        // 로컬 포트는 이미 열려 있다 — 붙는 동안 들어온 연결은 기다렸다가 이어진다.
        let mut app = std::net::TcpStream::connect(&local).expect("connect the link's port");
        app.set_read_timeout(Some(STEP)).unwrap();
        app.write_all(b"ping through the link").unwrap();
        let mut back = [0u8; 21];
        app.read_exact(&mut back).expect("echo through the link");
        assert_eq!(&back, b"ping through the link");
        a.wait_line("dial-back from", STEP);
        e.wait_line("dial-back to", STEP);
        let status = run(&["status"]);
        assert!(
            status.contains(&format!("link {serving_id} {service} {local} direct\n")),
            "{status}"
        );
        drop(app);
        assert_eq!(
            run(&["unlink", serving_id.as_str()]),
            format!("unlinked {serving_id} {service}\n")
        );

        // 7. 같은 설정 폴더로 `connect`를 따로 켜면 떠 있는 `expose`가 릴레이 자리를 내준다(T-58): 경고 한 줄이
        //    나오고 `status`가 그 릴레이를 displaced로 보이며, `connect`가 끝나면 자리가 돌아온다.
        //    상대는 떠 있지 않은 기기다 — `connect`가 찾다가 포기할 때까지 자리를 쥐고 있다.
        let serving_status = || {
            let out = std::process::Command::new(&bin)
                .args(["status", "--home", &serving])
                .env_remove("NLINK_HOME")
                .output()
                .expect("run status");
            assert!(out.status.success(), "status failed: {out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        assert!(serving_status().contains(" connected\n"), "before");
        let nobody = id(&home("nobody"));
        let mut c = Program::spawn(
            &bin,
            &[
                "connect",
                nobody.as_str(),
                "tcp:9",
                "--home",
                &serving,
                "--port",
                "0",
                "--bind",
                "127.0.0.1:0",
            ],
        );
        c.wait_line("'expose' is running from this settings folder", STEP);
        e.wait_line(
            "gave this device's place to another nexa-link program",
            STEP,
        );
        let during = serving_status();
        assert!(
            during.contains(" displaced\n") && !during.contains(" connected\n"),
            "{during}"
        );
        drop(c);
        e.wait_line("relay ready", STEP);
        assert!(serving_status().contains(" connected\n"), "after");
    }

    rt.block_on(server.shutdown()).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

/// 측정(판정하지 않는다 · DR-14): 끊긴 뒤 망이 돌아왔을 때 `connect`가 다시 잇기까지 걸리는 시간을
/// `connect.redial_on_change`를 끄고 · 켜고 잰다. 실제 실행 파일 둘 + 평문 loopback 릴레이. 제공 측과 릴레이를
/// 함께 내렸다가 `NLINK_REDIAL_OUTAGE`초(기본 30) 뒤에 같은 포트로 다시 올리고, 제공 측이 릴레이에 붙은
/// 때부터 `connect`의 `reconnected`까지를 잰다. 회차는 서로 다른 릴레이 · 홈으로 한꺼번에 돈다.
///
/// `NLINK_BIN=<실행 파일> cargo test -p nlink-iroh --features relay-test --test relay -- --ignored --nocapture redial_measure`
#[test]
#[ignore = "a measurement, not a check: needs NLINK_BIN and takes minutes"]
fn redial_measure() {
    let bin = std::env::var("NLINK_BIN").expect("set NLINK_BIN to the nexa-link program");
    let num = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let (runs, outage) = (num("NLINK_REDIAL_RUNS", 5), num("NLINK_REDIAL_OUTAGE", 30));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("redial-measure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    const STEP: Duration = Duration::from_secs(180);

    let one = |mode: &'static str, run: u64| -> (Duration, usize) {
        let home = |name: &str| {
            root.join(format!("{mode}-{run}-{name}"))
                .to_str()
                .expect("utf-8 path")
                .to_owned()
        };
        let id = |home: &str| {
            let out = std::process::Command::new(&bin)
                .args(["id", "--home", home])
                .env_remove("NLINK_HOME")
                .output()
                .expect("run id");
            assert!(out.status.success(), "id failed: {out:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        let (server, port) = rt.block_on(plain_relay(port_nobody_else_gets()));
        let (serving, asking) = (home("serving"), home("asking"));
        let (serving_id, asking_id) = (id(&serving), id(&asking));
        for (home, extra) in [
            (&serving, String::new()),
            (
                &asking,
                format!("connect.reconnect_max_secs=30\nconnect.redial_on_change={mode}\n"),
            ),
        ] {
            let text = format!(
                "net.relay=http://127.0.0.1:{port}\nnet.relay_quic_port=0\npath.direct_wait_secs=8\npath.dial_back_secs=0\nquic.idle_timeout_secs=10\n{extra}"
            );
            std::fs::write(std::path::Path::new(home).join("settings.conf"), text).unwrap();
        }
        let allow = format!("{asking_id}=tcp:9");
        let expose = || {
            let mut p = Program::spawn(
                &bin,
                &[
                    "expose",
                    "--allow",
                    &allow,
                    "--home",
                    &serving,
                    "--bind",
                    "127.0.0.1:0",
                ],
            );
            p.wait_line("relay ready", STEP);
            p
        };
        let e = expose();
        let mut c = Program::spawn(
            &bin,
            &[
                "connect",
                serving_id.as_str(),
                "tcp:9",
                "--home",
                &asking,
                "--bind",
                "127.0.0.1:0",
                "--port",
                "0",
            ],
        );
        c.wait_line("forward ", STEP);
        // 묻는 쪽이 제 릴레이에 붙은 뒤에 끊는다(오래 떠 있던 프로그램의 모습) — 켜지 않으면 붙기 전에 끊길 때가 많다.
        if std::env::var_os("NLINK_REDIAL_SETTLE").is_some()
            && !c.seen.iter().any(|line| line.contains("relay ready"))
        {
            c.wait_line("relay ready", STEP);
        }
        // 끊는다: 제공 측과 릴레이를 함께 내린다.
        drop(e);
        rt.block_on(server.shutdown()).unwrap();
        let cut = Instant::now();
        c.wait_line("reconnecting", STEP);
        std::thread::sleep(Duration::from_secs(outage).saturating_sub(cut.elapsed()));
        // 돌아온다: 같은 포트의 릴레이와 제공 측.
        let (again, same) = rt.block_on(plain_relay(port));
        assert_eq!(same, port);
        let up = Instant::now();
        let _e = expose();
        let back = Instant::now();
        c.wait_line("reconnected", STEP);
        let took = back.elapsed();
        if std::env::var_os("NLINK_REDIAL_TIMELINE").is_some() {
            // 다시 이어진 직후의 줄(묻는 쪽 릴레이가 언제 붙었는지)도 시간표에 넣는다.
            std::thread::sleep(Duration::from_millis(1500));
            while let Ok((at, line)) = c.lines.try_recv() {
                c.seen.push(line);
                c.at.push(at);
            }
            // 회차별 시간표: 릴레이가 다시 뜬 때를 0으로 한 묻는 쪽의 줄.
            let rel = |t: Instant| {
                if t >= up {
                    (t - up).as_secs_f64()
                } else {
                    -((up - t).as_secs_f64())
                }
            };
            let mut text = format!(
                "timeline {mode}-{run}: cut {:.1} · serving ready {:.1} · took {:.1}\n",
                rel(cut),
                rel(back),
                took.as_secs_f64()
            );
            for (line, at) in c.seen.iter().zip(&c.at) {
                if *at >= cut {
                    let short: String = line.chars().take(110).collect();
                    text.push_str(&format!("  {:+7.1}  {short}\n", rel(*at)));
                }
            }
            print!("{text}");
        }
        let tries = c
            .seen
            .iter()
            .filter(|line| line.contains("reconnect failed"))
            .count();
        drop(c);
        rt.block_on(again.shutdown()).unwrap();
        (took, tries)
    };

    // 한꺼번에 돌리는 수(기본 = 전부) — 부하가 결과를 바꾸는지 볼 때 줄인다.
    let batch = num("NLINK_REDIAL_BATCH", runs).max(1);
    let modes = std::env::var("NLINK_REDIAL_MODES").unwrap_or_else(|_| "off,on".into());
    for mode in ["off", "on"] {
        if !modes.split(',').any(|m| m == mode) {
            continue;
        }
        let mut results: Vec<(Duration, usize)> = Vec::new();
        let all: Vec<u64> = (0..runs).collect();
        for group in all.chunks(batch as usize) {
            results.extend(std::thread::scope(|scope| {
                let handles: Vec<_> = group
                    .iter()
                    .map(|&run| {
                        let one = &one;
                        scope.spawn(move || one(mode, run))
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("a run failed"))
                    .collect::<Vec<_>>()
            }));
        }
        results.sort();
        let secs: Vec<String> = results
            .iter()
            .map(|(took, tries)| format!("{:.1}s/{tries}", took.as_secs_f64()))
            .collect();
        println!(
            "redial {mode}: outage {outage}s · runs {runs} · back→reconnected median {:.1}s max {:.1}s · each(time/failed tries) {}",
            results[results.len() / 2].0.as_secs_f64(),
            results[results.len() - 1].0.as_secs_f64(),
            secs.join(" ")
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}
