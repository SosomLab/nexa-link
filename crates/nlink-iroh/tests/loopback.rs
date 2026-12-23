//! 루프백 통합 시험 — 한 프로세스에 끝점 둘(릴레이 없음 · 127.0.0.1 직접 주소). 외부 네트워크를 쓰지 않는다.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use nlink_core::policy::PathState;
use nlink_core::transport::{
    Connection, PeerAddr, RecvStream, SendStream, Transport, TransportErrorKind,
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
    let a = IrohTransport::bind(generate_secret(), loopback_opts())
        .await
        .unwrap();
    let b = IrohTransport::bind(generate_secret(), loopback_opts())
        .await
        .unwrap();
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
        bind_addrs: loopback_opts().bind_addrs,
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
