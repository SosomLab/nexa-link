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

/// 릴레이를 켠 끝점 둘을 만들고, A가 B를 **ID와 릴레이 주소만으로** 찾아 붙는다.
async fn pair_via_relay(
    relay: &str,
    guard: DatagramGuard,
) -> (IrohTransport, IrohTransport, IrohConnection, IrohConnection) {
    let opts = BindOptions {
        relay_urls: vec![relay.to_owned()],
        bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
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
    timeout(Duration::from_secs(15), async {
        wait_direct(&ca).await;
        wait_direct(&cb).await;
    })
    .await
    .expect("direct path must come up after meeting through the relay");
    println!("relay: direct path after {:?}", t0.elapsed());
    (a, b, ca, cb)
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
