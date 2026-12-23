//! 릴레이 구성 통합 시험 — 이 PC에서 시험용 릴레이 서버를 띄우고, 상대를 릴레이 주소만으로 찾아
//! 직접 경로로 옮겨 가는 흐름을 본다. 외부 네트워크를 쓰지 않는다(전부 127.0.0.1).
//!
//! `relay-test` 기능을 켰을 때만 만들어진다:
//! `cargo test -p nlink-iroh --features relay-test --test relay`(scripts/gate.sh full의 relay 단계).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use nlink_core::policy::{DatagramGuard, PathState};
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport,
};
use nlink_iroh::{generate_secret, BindOptions, IrohConnection, IrohTransport};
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
        assert!(
            relay_during < 4096,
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
