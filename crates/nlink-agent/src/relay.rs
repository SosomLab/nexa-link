//! 중계기 — 로컬 바이트 흐름(TCP · 표준 입출력)과 터널 스트림 하나를 양방향으로 잇는다.
//!
//! - 바이트를 버리지 않는다(DR-12 · TCP 경로). 받는 쪽이 느리면 읽기를 멈춰 원격 프로그램이 스스로 늦추게 한다.
//! - 터널 안에 쌓지 않는다 — 방향마다 고정 크기 버퍼 하나(A-2). 읽은 만큼 바로 쓴다(A-1).
//! - 반닫힘을 그대로 옮긴다: 로컬 EOF → 스트림 `finish` / 스트림 EOF → 로컬 쓰기 닫기. 반대 방향은 계속 흐른다.
//! - 어느 한쪽이 오류로 끝나면 양방향을 함께 끊는다(스트림 `reset` + `stop`).

use std::io;

use nlink_core::class::RateMeter;
use nlink_core::transport::{RecvStream, SendStream, TransportError, TransportErrorKind};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Duration, Instant};

/// 등급 판정 구간.
const WINDOW: Duration = Duration::from_millis(RateMeter::WINDOW_MS);

/// 중계 설정.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayConfig {
    /// 방향마다 쓰는 버퍼 크기(바이트). 작을수록 터널 안에 덜 쌓인다.
    pub buf_size: usize,
    /// 초당 이만큼 넘게 보내는 스트림은 같은 연결의 다른 스트림 뒤로 돌린다(A-4). 0이면 끈다.
    pub bulk_bytes_per_sec: u64,
}

impl RelayConfig {
    /// 기본 버퍼 크기.
    pub const DEFAULT_BUF_SIZE: usize = 16 * 1024;
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            buf_size: Self::DEFAULT_BUF_SIZE,
            bulk_bytes_per_sec: 0,
        }
    }
}

/// 중계가 끝난 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayEnd {
    /// 양방향이 모두 정상적으로 닫혔다.
    Clean,
    /// 로컬 쪽 입출력 오류.
    Local(io::ErrorKind),
    /// 터널 쪽 오류.
    Transport(TransportErrorKind),
}

/// 중계 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayOutcome {
    /// 로컬 → 상대로 보낸 바이트.
    pub to_peer: u64,
    /// 상대 → 로컬로 넘긴 바이트.
    pub from_peer: u64,
    /// 끝난 까닭.
    pub end: RelayEnd,
}

enum Stop {
    Local(io::ErrorKind),
    Transport(TransportErrorKind),
}

impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Self::Local(e.kind())
    }
}

impl From<TransportError> for Stop {
    fn from(e: TransportError) -> Self {
        Self::Transport(e.kind)
    }
}

/// 로컬 읽기/쓰기 반쪽과 터널 스트림을 끝날 때까지 잇는다.
pub async fn relay<LR, LW, S, R>(
    mut local_rd: LR,
    mut local_wr: LW,
    mut send: S,
    mut recv: R,
    cfg: RelayConfig,
) -> RelayOutcome
where
    LR: AsyncRead + Unpin + Send,
    LW: AsyncWrite + Unpin + Send,
    S: SendStream,
    R: RecvStream,
{
    let size = cfg.buf_size.max(1);
    let mut to_peer = 0u64;
    let mut from_peer = 0u64;

    let result = {
        let (send, recv) = (&mut send, &mut recv);
        let (to_peer, from_peer) = (&mut to_peer, &mut from_peer);
        let up = async move {
            let mut buf = vec![0u8; size];
            let mut meter = RateMeter::new(cfg.bulk_bytes_per_sec);
            let mut window = Instant::now();
            loop {
                // 로컬 쪽이 줄 것을 기다리는 동안에도 직접 경로 고정을 지킨다(`keep_direct`는 끝나지 않는다 —
                // 읽기가 취소되는 일은 없다). 읽을 것이 이미 있으면 읽기가 먼저라 그쪽은 돌지도 않는다.
                let n = tokio::select! {
                    biased;
                    n = local_rd.read(&mut buf) => n?,
                    () = send.keep_direct() => unreachable!("keep_direct never ends"),
                };
                if n == 0 {
                    send.finish().await?;
                    return Ok::<(), Stop>(());
                }
                if meter.enabled() {
                    // 쓰기 전에 판정한다 — 오래 쉬다 온 작은 쓰기가 앞 등급(Bulk)으로 나가지 않게.
                    let elapsed = window.elapsed();
                    if elapsed >= WINDOW {
                        let before = meter.class();
                        let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
                        let now = meter.close_window(ms);
                        if now != before {
                            send.set_class(now);
                        }
                        window = Instant::now();
                    }
                    meter.add(n);
                }
                send.write_all(&buf[..n]).await?;
                *to_peer += n as u64;
                crate::activity::bump(n);
            }
        };
        let down = async move {
            let mut buf = vec![0u8; size];
            loop {
                let n = recv.read(&mut buf).await?;
                if n == 0 {
                    local_wr.shutdown().await?;
                    return Ok::<(), Stop>(());
                }
                crate::activity::bump(n);
                local_wr.write_all(&buf[..n]).await?;
                // 로컬 쪽이 버퍼를 두는 통로(표준 출력은 줄 단위로 모은다)여도 받은 즉시 내보낸다.
                // 이게 없으면 줄바꿈으로 끝나지 않는 바이트(예: SSH 키 교환)가 버퍼에 남아 양쪽이 서로 기다린다.
                local_wr.flush().await?;
                *from_peer += n as u64;
            }
        };
        tokio::try_join!(up, down)
    };

    let end = match result {
        Ok(_) => RelayEnd::Clean,
        Err(stop) => {
            send.reset();
            recv.stop();
            match stop {
                Stop::Local(k) => RelayEnd::Local(k),
                Stop::Transport(k) => RelayEnd::Transport(k),
            }
        }
    };
    RelayOutcome {
        to_peer,
        from_peer,
        end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::MemHub;
    use nlink_core::id::PeerId;
    use nlink_core::transport::{Connection, PeerAddr, Transport};
    use tokio::io::{duplex, split};

    type Ends = (crate::mem::MemSend, crate::mem::MemRecv);

    /// 메모리 전송으로 이어진 스트림의 양 끝.
    async fn stream_pair() -> (Ends, Ends) {
        let hub = MemHub::new();
        let a = hub.endpoint(PeerId::from_bytes([1; 32]));
        let b = hub.endpoint(PeerId::from_bytes([2; 32]));
        let ca = a
            .connect(&PeerAddr::new(b.local_id()))
            .await
            .expect("connect");
        let cb = b.accept().await.expect("accept");
        let near = ca.open_stream().await.expect("open");
        let far = cb.accept_stream().await.expect("accept stream");
        (near, far)
    }

    #[tokio::test]
    async fn carries_both_ways_and_half_closes() {
        let ((send, recv), (mut far_send, mut far_recv)) = stream_pair().await;
        let (mut app, agent_side) = duplex(64);
        let (rd, wr) = split(agent_side);
        let task = tokio::spawn(relay(
            rd,
            wr,
            send,
            recv,
            RelayConfig {
                buf_size: 8,
                bulk_bytes_per_sec: 0,
            },
        ));

        app.write_all(b"hello tunnel").await.expect("app write");
        let mut got = [0u8; 12];
        let mut n = 0;
        while n < got.len() {
            n += far_recv.read(&mut got[n..]).await.expect("far read");
        }
        assert_eq!(&got, b"hello tunnel");

        // 로컬이 쓰기를 닫아도 반대 방향은 계속 흐른다.
        app.shutdown().await.expect("app shutdown");
        assert_eq!(far_recv.read(&mut got).await.expect("far eof"), 0);
        far_send.write_all(b"still open").await.expect("far write");
        far_send.finish().await.expect("far finish");
        let mut back = Vec::new();
        app.read_to_end(&mut back).await.expect("app read");
        assert_eq!(back, b"still open");

        let out = task.await.expect("join");
        assert_eq!(
            out,
            RelayOutcome {
                to_peer: 12,
                from_peer: 10,
                end: RelayEnd::Clean
            }
        );
    }

    #[tokio::test]
    async fn large_transfer_keeps_every_byte_in_order() {
        const TOTAL: usize = 4 * 1024 * 1024;
        let ((send, recv), (mut far_send, mut far_recv)) = stream_pair().await;
        let (app, agent_side) = duplex(1024);
        let (rd, wr) = split(agent_side);
        let task = tokio::spawn(relay(
            rd,
            wr,
            send,
            recv,
            RelayConfig {
                buf_size: 4096,
                bulk_bytes_per_sec: 0,
            },
        ));
        let (mut app_rd, mut app_wr) = split(app);

        // 먼 쪽은 받은 것을 그대로 되돌린다.
        let echo = tokio::spawn(async move {
            let mut buf = [0u8; 3000];
            loop {
                let n = far_recv.read(&mut buf).await.expect("echo read");
                if n == 0 {
                    far_send.finish().await.expect("echo finish");
                    return;
                }
                far_send.write_all(&buf[..n]).await.expect("echo write");
            }
        });
        let writer = tokio::spawn(async move {
            let mut sent = 0usize;
            let mut chunk = [0u8; 7001];
            while sent < TOTAL {
                let n = chunk.len().min(TOTAL - sent);
                for (i, b) in chunk[..n].iter_mut().enumerate() {
                    *b = ((sent + i) % 251) as u8;
                }
                app_wr.write_all(&chunk[..n]).await.expect("write");
                sent += n;
            }
            app_wr.shutdown().await.expect("shutdown");
        });
        let mut seen = 0usize;
        let mut buf = [0u8; 5000];
        loop {
            let n = app_rd.read(&mut buf).await.expect("read");
            if n == 0 {
                break;
            }
            for (i, b) in buf[..n].iter().enumerate() {
                assert_eq!(*b, ((seen + i) % 251) as u8, "byte {} differs", seen + i);
            }
            seen += n;
        }
        assert_eq!(seen, TOTAL);
        writer.await.expect("writer");
        echo.await.expect("echo");
        let out = task.await.expect("join");
        assert_eq!(
            out,
            RelayOutcome {
                to_peer: TOTAL as u64,
                from_peer: TOTAL as u64,
                end: RelayEnd::Clean
            }
        );
    }

    #[tokio::test]
    async fn buffered_local_writer_still_delivers_at_once() {
        // 표준 출력처럼 스스로 모아 두는 쓰기 통로 — flush하지 않으면 상대에게 닿지 않는다.
        let ((send, recv), (mut far_send, _far_recv)) = stream_pair().await;
        let (mut app, agent_side) = duplex(64);
        let (rd, wr) = split(agent_side);
        let wr = tokio::io::BufWriter::with_capacity(4096, wr);
        let _task = tokio::spawn(relay(rd, wr, send, recv, RelayConfig::default()));

        far_send
            .write_all(b"no newline, stream stays open")
            .await
            .expect("far write");
        let mut got = [0u8; 29];
        let read =
            tokio::time::timeout(std::time::Duration::from_secs(5), app.read_exact(&mut got)).await;
        assert!(
            read.is_ok(),
            "bytes must reach the local side without waiting for more data or a close"
        );
        assert_eq!(&got, b"no newline, stream stays open");
    }

    #[tokio::test]
    async fn peer_reset_ends_both_directions() {
        let ((send, recv), (mut far_send, mut far_recv)) = stream_pair().await;
        let (mut app, agent_side) = duplex(64);
        let (rd, wr) = split(agent_side);
        let task = tokio::spawn(relay(rd, wr, send, recv, RelayConfig::default()));

        far_send.reset();
        let out = task.await.expect("join");
        assert_eq!(out.end, RelayEnd::Transport(TransportErrorKind::Reset));
        // 로컬 쪽은 닫힌 것을 본다.
        let mut buf = [0u8; 8];
        assert_eq!(app.read(&mut buf).await.expect("app read"), 0);
        // 먼 쪽의 받는 반도 끊긴다(우리 보내는 반이 reset됐다).
        assert_eq!(
            far_recv.read(&mut buf).await.map_err(|e| e.kind),
            Err(TransportErrorKind::Reset)
        );
    }

    #[tokio::test]
    async fn local_close_without_data_is_clean() {
        let ((send, recv), (mut far_send, mut far_recv)) = stream_pair().await;
        let (app, agent_side) = duplex(64);
        let (rd, wr) = split(agent_side);
        let task = tokio::spawn(relay(rd, wr, send, recv, RelayConfig::default()));
        let (mut app_rd, mut app_wr) = split(app);
        app_wr.shutdown().await.expect("shutdown");
        let mut buf = [0u8; 8];
        assert_eq!(far_recv.read(&mut buf).await.expect("far eof"), 0);
        far_send.finish().await.expect("finish");
        assert_eq!(app_rd.read(&mut buf).await.expect("app eof"), 0);
        let out = task.await.expect("join");
        assert_eq!(
            out,
            RelayOutcome {
                to_peer: 0,
                from_peer: 0,
                end: RelayEnd::Clean
            }
        );
    }
}
