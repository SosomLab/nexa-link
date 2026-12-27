//! 루프백 통합 시험 — 한 프로세스에 끝점 둘(릴레이 없음 · 127.0.0.1 직접 주소). 외부 네트워크를 쓰지 않는다.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use nlink_core::policy::{DatagramGuard, PathState};
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport, TransportErrorKind,
};
use nlink_iroh::{generate_secret, peer_id_of, BindOptions, IrohConnection, IrohTransport};
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(30);
/// 왕복 크기(한 방향).
const BULK: usize = 4 * 1024 * 1024;

fn loopback_opts() -> BindOptions {
    BindOptions {
        relay_urls: Vec::new(),
        bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        ..BindOptions::default()
    }
}

/// 결정적 무늬(i번째 바이트) — 내용 대조용.
fn pattern(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u32).wrapping_mul(31).wrapping_add(seed as u32) as u8)
        .collect()
}

async fn read_to_end(r: &mut impl RecvStream) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf).await.unwrap();
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&buf[..n]);
    }
}

async fn pair() -> (IrohTransport, IrohTransport, IrohConnection, IrohConnection) {
    pair_with(loopback_opts()).await
}

async fn pair_with(
    opts: BindOptions,
) -> (IrohTransport, IrohTransport, IrohConnection, IrohConnection) {
    let a = IrohTransport::bind(generate_secret(), opts.clone())
        .await
        .unwrap();
    let b = IrohTransport::bind(generate_secret(), opts).await.unwrap();
    let b_addr = b.local_addr();
    assert!(b_addr.relay.is_none(), "relay must be off by default");
    assert!(
        b_addr.direct.iter().any(|s| s.ip().is_loopback()),
        "bound loopback address must be advertised"
    );
    // 루프백 주소만 건넨다(다른 인터페이스 주소를 쓰지 않게).
    let mut hint = PeerAddr::new(b_addr.id);
    hint.direct = b_addr
        .direct
        .into_iter()
        .filter(|s| s.ip().is_loopback())
        .collect();
    let (ca, cb) = tokio::join!(a.connect(&hint), b.accept());
    (a, b, ca.unwrap(), cb.unwrap())
}

async fn wait_direct(c: &IrohConnection) {
    let mut st = c.path_state();
    while st != PathState::Direct {
        st = c.path_changed(st).await.unwrap();
    }
}

#[test]
fn secret_maps_to_stable_id() {
    let s = generate_secret();
    assert_eq!(peer_id_of(&s), peer_id_of(&s));
    assert_ne!(peer_id_of(&s), peer_id_of(&generate_secret()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bad_relay_url_is_rejected() {
    let opts = BindOptions {
        relay_urls: vec!["not a url".into()],
        ..loopback_opts()
    };
    let e = IrohTransport::bind(generate_secret(), opts)
        .await
        .unwrap_err();
    assert_eq!(e.kind, TransportErrorKind::Other);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_roundtrip_reset_stop() {
    timeout(LIMIT, async {
        let (a, b, ca, cb) = pair().await;

        // 상호 인증된 상대 ID.
        assert_eq!(ca.peer(), b.local_id());
        assert_eq!(cb.peer(), a.local_id());

        // 직접 경로.
        wait_direct(&ca).await;
        wait_direct(&cb).await;
        assert_eq!(ca.path_state(), PathState::Direct);
        assert_eq!(cb.path_state(), PathState::Direct);

        // 1) 양방향 대량 왕복 — 양쪽이 각자 자기 송신 반에 직접 경로 고정을 건다.
        let (mut sa, mut ra) = ca.open_stream().await.unwrap();
        sa.restrict_to_direct().unwrap();
        sa.write_all(b"hi").await.unwrap(); // 상대가 스트림을 보게 첫 바이트를 보낸다.
        let (mut sb, mut rb) = cb.accept_stream().await.unwrap();
        sb.restrict_to_direct().unwrap();
        let mut hi = [0u8; 2];
        let mut got = 0;
        while got < 2 {
            got += rb.read(&mut hi[got..]).await.unwrap();
        }
        assert_eq!(&hi, b"hi");

        let up = pattern(1, BULK);
        let down = pattern(2, BULK);
        let a_side = async {
            sa.write_all(&up).await.unwrap();
            sa.finish().await.unwrap();
        };
        let b_side = async {
            sb.write_all(&down).await.unwrap();
            sb.finish().await.unwrap();
        };
        let (_, _, at_b, at_a) =
            tokio::join!(a_side, b_side, read_to_end(&mut rb), read_to_end(&mut ra));
        assert_eq!(at_b.len(), BULK);
        assert!(at_b == up, "a->b payload mismatch");
        assert_eq!(at_a.len(), BULK);
        assert!(at_a == down, "b->a payload mismatch");
        // finish 뒤 다시 읽어도 0.
        let mut one = [0u8; 1];
        assert_eq!(ra.read(&mut one).await.unwrap(), 0);
        assert_eq!(ca.path_state(), PathState::Direct);

        // 2) reset — 받는 쪽 읽기가 Reset으로 끝난다.
        let (mut s2, _r2) = ca.open_stream().await.unwrap();
        s2.write_all(b"x").await.unwrap();
        let (_s2b, mut r2b) = cb.accept_stream().await.unwrap();
        s2.reset();
        let mut buf = [0u8; 16];
        let kind = loop {
            match r2b.read(&mut buf).await {
                Ok(0) => panic!("reset stream must not end cleanly"),
                Ok(_) => continue,
                Err(e) => break e.kind,
            }
        };
        assert_eq!(kind, TransportErrorKind::Reset);

        // 3) stop — 보내는 쪽 쓰기가 Reset으로 끝난다.
        let (mut s3, _r3) = ca.open_stream().await.unwrap();
        s3.restrict_to_direct().unwrap();
        s3.write_all(b"y").await.unwrap();
        let (_s3b, mut r3b) = cb.accept_stream().await.unwrap();
        r3b.stop();
        let chunk = vec![0u8; 64 * 1024];
        let kind = loop {
            if let Err(e) = s3.write_all(&chunk).await {
                break e.kind;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        assert_eq!(kind, TransportErrorKind::Reset);

        // 4) 연결 닫기 — 경로 대기가 오류로 끝나고, 끝점 닫기 뒤 accept는 Closed.
        ca.close("test done");
        let e = cb.path_changed(PathState::Direct).await;
        assert!(e.is_err() || e == Ok(PathState::None), "unexpected: {e:?}");
        a.close().await;
        b.close().await;
        let e = b.accept().await.unwrap_err();
        assert_eq!(e.kind, TransportErrorKind::Closed);
    })
    .await
    .expect("test timed out");
}

/// RDP UDP 한 패킷(약 1232바이트) + 흐름 번호(4바이트).
const RDP_DGRAM: usize = 1232 + 4;

/// 데이터그램 하나를 받는다(시험용 짧은 제한).
async fn recv_dgram(c: &IrohConnection) -> Vec<u8> {
    timeout(Duration::from_secs(5), c.recv_datagram())
        .await
        .expect("datagram did not arrive")
        .unwrap()
}

/// 같은 기기(같은 신원)가 연결을 둘 열어도 둘 다 `direct_only` 데이터그램을 보낼 수 있다(`selected` 보호).
///
/// iroh는 선택 경로를 연결마다가 아니라 **상대 기기마다 하나** 둔다 — 둘째 연결의 직접 경로는 "선택됨"이 되지
/// 않는다. `selected`가 "선택된 직접 경로가 있을 때"만 보면 둘째 연결의 UDP가 릴레이 없이도 전부 버려진다
/// (12-26: `connect` 둘 · 앞 `connect`가 닫는 말 없이 죽은 뒤의 새 `connect` — 협업 세션 재현).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_connection_from_the_same_peer_can_send_datagrams_too() {
    timeout(LIMIT, async {
        let opts = BindOptions {
            datagram_guard: DatagramGuard::Selected,
            ..loopback_opts()
        };
        let secret = generate_secret();
        let a1 = IrohTransport::bind(secret, opts.clone()).await.unwrap();
        let a2 = IrohTransport::bind(secret, opts.clone()).await.unwrap();
        let b = IrohTransport::bind(generate_secret(), opts).await.unwrap();
        let b_addr = b.local_addr();
        let mut hint = PeerAddr::new(b_addr.id);
        hint.direct = b_addr
            .direct
            .into_iter()
            .filter(|s| s.ip().is_loopback())
            .collect();
        let mut held = Vec::new();
        for (nth, a) in [&a1, &a2].into_iter().enumerate() {
            let (ca, cb) = tokio::join!(a.connect(&hint), b.accept());
            let (ca, cb) = (ca.unwrap(), cb.unwrap());
            wait_direct(&ca).await;
            wait_direct(&cb).await;
            // 양쪽 모두: 직접 경로뿐인 연결에서 direct_only 데이터그램이 나가고 닿는다.
            let down = pattern(3, 600);
            assert_eq!(
                cb.send_datagram(&down, true),
                Ok(()),
                "connection {nth}: the serving side was held"
            );
            assert_eq!(recv_dgram(&ca).await, down);
            let up = pattern(4, 600);
            assert_eq!(
                ca.send_datagram(&up, true),
                Ok(()),
                "connection {nth}: the connecting side was held"
            );
            assert_eq!(recv_dgram(&cb).await, up);
            // 앞 연결을 살려 둔 채 다음 연결을 연다.
            held.push((ca, cb));
        }
        // 둘째가 붙은 뒤에도 첫째는 그대로 보낸다.
        let (ca, cb) = &held[0];
        assert_eq!(cb.send_datagram(b"still", true), Ok(()));
        assert_eq!(recv_dgram(ca).await, b"still");
        a1.close().await;
        a2.close().await;
        b.close().await;
    })
    .await
    .expect("test timed out");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_datagrams() {
    timeout(LIMIT, async {
        let (a, b, ca, cb) = pair().await;
        wait_direct(&ca).await;
        wait_direct(&cb).await;

        // 1) 최대 크기 — 처음 값(초기 MTU 1200 기준)과 경로 MTU 탐색 뒤 값.
        let first = ca.max_datagram_size().expect("datagrams must be enabled");
        println!("max_datagram_size: initial = {first}");
        let start = Instant::now();
        let mut now = first;
        while now < RDP_DGRAM && start.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(20)).await;
            now = ca.max_datagram_size().unwrap();
        }
        println!(
            "max_datagram_size: after {:?} = {now} (peer side = {:?})",
            start.elapsed(),
            cb.max_datagram_size()
        );
        assert!(now >= RDP_DGRAM, "max datagram size {now} < {RDP_DGRAM}");
        while cb.max_datagram_size().unwrap() < RDP_DGRAM {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // 2) 양방향 왕복(내용 일치) — 4) direct_only=true가 직접 경로에서 통과.
        let up = pattern(7, RDP_DGRAM);
        ca.send_datagram(&up, false).unwrap();
        assert_eq!(recv_dgram(&cb).await, up);
        let down = pattern(9, RDP_DGRAM);
        cb.send_datagram(&down, true).unwrap();
        assert_eq!(recv_dgram(&ca).await, down);
        ca.send_datagram(b"direct", true).unwrap();
        assert_eq!(recv_dgram(&cb).await, b"direct");

        // 3) 너무 큰 것은 TooLarge.
        //    상한을 읽은 뒤 보내기 전에 경로 MTU 탐색이 한 걸음 나가면 상한이 커져 한 바이트 큰 것이
        //    들어간다(이 시험만 100회 중 2회 — 협업 세션 재현) — 보낸 뒤에도 상한이 그대로일 때만 본다.
        //    그 사이에 나간 것은 뒤에서 읽지 않는다.
        loop {
            let max = ca.max_datagram_size().unwrap();
            let sent = ca.send_datagram(&vec![0u8; max + 1], false);
            if ca.max_datagram_size() == Some(max) {
                assert_eq!(sent, Err(DatagramError::TooLarge));
                break;
            }
        }
        assert_eq!(
            ca.send_datagram(&vec![0u8; 64 * 1024], true),
            Err(DatagramError::TooLarge)
        );

        // 6) 연결을 닫으면 recv_datagram이 오류 · 보내기는 Closed.
        ca.close("test done");
        assert!(ca.recv_datagram().await.is_err());
        // 위 5)의 고리에서 상한이 바뀌는 틈에 실제로 나간 데이터그램이 남아 있을 수 있다 — 오류가 나올
        // 때까지 읽어 버린다(전에는 첫 읽기만 보고 단언해 가끔 실패했다).
        timeout(Duration::from_secs(10), async {
            while cb.recv_datagram().await.is_ok() {}
        })
        .await
        .expect("recv_datagram must end after close");
        assert_eq!(ca.send_datagram(b"x", false), Err(DatagramError::Closed));
        a.close().await;
        b.close().await;
    })
    .await
    .expect("test timed out");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn initial_mtu_carries_rdp_datagram_from_the_start() {
    // 6) 처음 MTU를 1280으로 주면 경로 MTU 탐색을 기다리지 않고 1236바이트(RDP UDP 1232 + 흐름
    //    번호 4)가 실린다. 주지 않으면 연결 직후에는 실리지 않는다(라이브러리 기본 1200).
    timeout(LIMIT, async {
        // 기본값 쪽은 기록만 한다 — 접속 측은 연결이 끝날 때 탐색이 이미 한 걸음 나가 있을 수
        // 있어(시점에 따라 다름) 단언하지 않는다. 받는 측은 탐색 전이라 1162가 보인다.
        let (a, b, ca, cb) = pair().await;
        println!(
            "initial max_datagram_size: default = {:?} / accept side {:?}",
            ca.max_datagram_size(),
            cb.max_datagram_size()
        );
        drop((ca, cb));
        a.close().await;
        b.close().await;

        let opts = BindOptions {
            initial_mtu: Some(1280),
            ..loopback_opts()
        };
        let (a, b, ca, cb) = pair_with(opts).await;
        let first = ca.max_datagram_size().unwrap();
        println!(
            "initial max_datagram_size: initial_mtu 1280 = {first} / accept side {:?}",
            cb.max_datagram_size()
        );
        assert!(first >= 1236, "1280 must carry 1236 bytes at once: {first}");
        assert!(cb.max_datagram_size().unwrap() >= 1236);
        let payload = vec![0x5a_u8; 1236];
        ca.send_datagram(&payload, true).unwrap();
        assert_eq!(recv_dgram(&cb).await, payload);
        a.close().await;
        b.close().await;
    })
    .await
    .expect("test timed out");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn datagram_flood_never_blocks_and_newest_survives() {
    // 5) 받는 쪽이 읽지 않을 때 많이 보내도 막히지 않는다 — 작은 송신 버퍼로 오래된 것부터 버린다.
    const BUF: usize = 16 * 1024;
    const N: u32 = 10_000;
    timeout(LIMIT, async {
        let opts = BindOptions {
            datagram_send_buffer: Some(BUF),
            ..loopback_opts()
        };
        let (a, b, ca, cb) = pair_with(opts).await;
        wait_direct(&ca).await;
        wait_direct(&cb).await;
        assert!(ca.max_datagram_size().unwrap() <= BUF);

        let mut buf = pattern(3, 1100);
        let start = Instant::now();
        for seq in 0..N {
            buf[..4].copy_from_slice(&seq.to_be_bytes());
            ca.send_datagram(&buf, false).unwrap();
        }
        let took = start.elapsed();
        println!("flood: {N} x {} bytes queued in {took:?}", buf.len());
        assert!(
            took < Duration::from_secs(5),
            "send_datagram blocked: {took:?}"
        );

        // 잠시 뒤 표지 하나 — 밀렸던 낡은 것은 버려지고 최신은 닿는다.
        tokio::time::sleep(Duration::from_millis(300)).await;
        ca.send_datagram(b"MARK", false).unwrap();
        let mut got = 0u32;
        loop {
            let d = recv_dgram(&cb).await;
            if d == b"MARK" {
                break;
            }
            got += 1;
        }
        println!("flood: received {got} of {N} before marker");
        assert!(got < N, "nothing was dropped with a {BUF}-byte buffer");
        a.close().await;
        b.close().await;
    })
    .await
    .expect("test timed out");
}

/// 릴레이 토큰은 평문(`http://`) 릴레이와 함께 쓸 수 없다 — 묶기 전에 거절한다.
/// 실패한 핸드셰이크는 수락 고리를 끝내지 않는다 — 다른 프로토콜로 두드린 뒤에도 바른 접속이 받아진다.
/// (전에는 실패 하나가 `accept`의 오류가 되어 제공 측 전체가 끝났다 · DR-21.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_handshakes_do_not_end_accepting() {
    use iroh::endpoint::presets;
    let server = IrohTransport::bind(generate_secret(), loopback_opts())
        .await
        .unwrap();
    let addr = server.local_addr();
    let target = iroh::EndpointAddr::from_parts(
        iroh::PublicKey::from_bytes(addr.id.as_bytes()).unwrap(),
        addr.direct.iter().copied().map(iroh::TransportAddr::Ip),
    );
    // 틀린 프로토콜 이름으로 여러 번 두드린다 — 전부 핸드셰이크에서 실패한다.
    let stranger = iroh::Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .unwrap()
        .bind()
        .await
        .unwrap();
    // 수락을 기다리는 동안 두드린다 — 수락은 오류로 끝나지 않고 계속 기다려야 한다.
    let accepting = tokio::spawn({
        let server = server.clone();
        async move { server.accept().await }
    });
    for _ in 0..3 {
        let knocked = timeout(LIMIT, stranger.connect(target.clone(), b"not-nexa-link")).await;
        assert!(
            knocked.unwrap().is_err(),
            "a foreign protocol must not connect"
        );
    }
    assert!(
        !accepting.is_finished(),
        "a failed handshake ended accepting"
    );
    let client = IrohTransport::bind(generate_secret(), loopback_opts())
        .await
        .unwrap();
    let conn = timeout(LIMIT, client.connect(&addr))
        .await
        .unwrap()
        .unwrap();
    let accepted = timeout(LIMIT, accepting).await.unwrap().unwrap().unwrap();
    assert_eq!(accepted.peer(), client.local_id());
    assert_eq!(conn.peer(), server.local_id());
    stranger.close().await;
}

#[tokio::test]
async fn relay_token_is_refused_with_a_plain_http_relay() {
    let opts = BindOptions {
        relay_urls: vec![
            "https://relay.example".to_owned(),
            "http://127.0.0.1:9".to_owned(),
        ],
        relay_token: Some("t".to_owned()),
        bind_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        ..BindOptions::default()
    };
    let err = IrohTransport::bind(generate_secret(), opts)
        .await
        .expect_err("must be refused");
    assert!(err.to_string().contains("https"), "{err}");
}

/// 릴레이 표기는 iroh가 끝점 ID를 글로 쓰는 방식과 같아야 한다(릴레이 서버 설정이 그 글을 읽는다).
#[tokio::test]
async fn relay_id_matches_what_iroh_prints_for_the_endpoint() {
    let secret = generate_secret();
    let id = nlink_iroh::peer_id_of(&secret);
    let text = nlink_iroh::relay_id_of(&id).expect("valid key");
    let key: iroh::PublicKey = text.parse().expect("iroh must read it back");
    assert_eq!(key.as_bytes(), id.as_bytes());
    assert_eq!(
        text,
        iroh::SecretKey::from_bytes(&secret).public().to_string()
    );
}

/// `external_addrs`로 준 주소는 이 끝점이 상대에게 알리는 주소 목록에 들어간다 — 서버 없이 공인 주소를
/// 직접 경로 후보로 넣는 수단(`net.external_addr`). 주지 않으면 들어가지 않는다.
#[tokio::test]
async fn a_configured_external_address_is_advertised() {
    // 문서용 주소(RFC 5737) — 아무 데도 닿지 않는다. 여기서는 목록에 실리는지만 본다.
    let outside: SocketAddr = "192.0.2.7:4242".parse().expect("addr");
    let with = BindOptions {
        external_addrs: vec![outside],
        ..loopback_opts()
    };
    let a = IrohTransport::bind(generate_secret(), with)
        .await
        .expect("bind");
    let b = IrohTransport::bind(generate_secret(), loopback_opts())
        .await
        .expect("bind");
    let seen = tokio::time::timeout(LIMIT, async {
        loop {
            if a.local_addr().direct.contains(&outside) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(seen.is_ok(), "addresses: {:?}", a.local_addr().direct);
    assert!(!b.local_addr().direct.contains(&outside));
    a.close().await;
    b.close().await;
}
