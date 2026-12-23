//! 접속 기록 — 기록 줄의 모양(순수 함수)과 파일로 내보내기(옵션 `audit.file`).
//!
//! 콘솔 기록과 파일 기록은 같은 줄을 쓴다. 다른 점은 둘뿐이다: 파일에는 시각(UTC)이 앞에 붙고,
//! 기기 ID를 줄이지 않고 다 적는다(나중에 누구였는지 가려낼 수 있어야 한다).

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use nlink_agent::tunnel::StreamReport;
use nlink_core::policy::EndReason;

use crate::platform;

/// 유닉스 초를 UTC 시각 글로(`2026-12-24T04:35:00Z`). 달력 계산은 그레고리력 규칙 그대로다.
pub(crate) fn utc(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // 날짜 수 → 연 · 월 · 일(3월 1일을 한 해의 시작으로 두는 400년 주기 계산).
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// 스트림 · 흐름 하나가 끝난 기록 줄. `peer`는 적을 기기 ID 글(콘솔은 줄인 것 · 파일은 전체).
pub(crate) fn stream_line(r: &StreamReport, peer: &str) -> String {
    let service = r.service.map_or_else(|| "-".to_owned(), |s| s.to_string());
    let reply = r.reply.map_or_else(|| "-".to_owned(), |x| format!("{x:?}"));
    if r.revoked {
        return format!("revoked peer={peer} service={service} (access withdrawn while open)");
    }
    match (r.outcome, r.datagrams) {
        (Some(o), _) => format!(
            "stream peer={peer} service={service} reply={reply} sent={} received={} end={:?}",
            o.to_peer, o.from_peer, o.end
        ),
        (None, Some(d)) => format!(
            "flow peer={peer} service={service} reply={reply} sent={} received={} dropped={}",
            d.sent, d.received, d.dropped
        ),
        (None, None) => format!("stream peer={peer} service={service} reply={reply}"),
    }
}

/// 경로 정책이 연결을 끝낸 기록 줄.
pub(crate) fn path_ended_line(peer: &str, reason: EndReason) -> String {
    format!("path ended peer={peer} reason={reason:?}")
}

/// 기록 파일 — 한 줄씩 덧붙인다. 크기가 상한에 닿으면 `<파일>.1`로 넘기고 새로 시작한다(한 세대만
/// 남긴다 — 디스크를 끝없이 쓰지 않는다).
#[derive(Debug)]
pub(crate) struct AuditFile {
    path: PathBuf,
    max_bytes: u64,
    /// 쓰기에 실패한 상태 — 경고는 실패가 시작될 때 한 번만 낸다.
    failed: AtomicBool,
}

impl AuditFile {
    pub(crate) fn new(path: PathBuf, max_bytes: u64) -> Self {
        Self {
            path,
            max_bytes,
            failed: AtomicBool::new(false),
        }
    }

    /// 지금 시각을 붙여 한 줄을 덧붙인다. 실패해도 터널은 계속 돈다(경고만 낸다).
    pub(crate) fn append(&self, line: &str) {
        self.append_at(nlink_core::acl::unix_now(), line);
    }

    fn append_at(&self, now: u64, line: &str) {
        match self.write(now, line) {
            Ok(()) => self.failed.store(false, Ordering::Relaxed),
            Err(e) => {
                if !self.failed.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "warning: audit log {}: {e} (the tunnel keeps running without it)",
                        self.path.display()
                    );
                }
            }
        }
    }

    fn write(&self, now: u64, line: &str) -> io::Result<()> {
        if fs::metadata(&self.path).is_ok_and(|m| m.len() >= self.max_bytes) {
            let mut old = self.path.clone().into_os_string();
            old.push(".1");
            fs::rename(&self.path, old)?;
        }
        // 한 번의 쓰기로 한 줄 — 덧붙이기 모드라 다른 프로세스의 줄과 섞이지 않는다.
        platform::append_private_file(&self.path)?
            .write_all(format!("{} {line}\n", utc(now)).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nlink_agent::relay::{RelayEnd, RelayOutcome};
    use nlink_core::id::PeerId;
    use nlink_core::service::Service;
    use nlink_core::wire::Reply;

    #[test]
    fn utc_follows_the_calendar() {
        for (secs, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_868_799, "2000-02-29T23:59:59Z"),
            (1_735_646_401, "2024-12-31T12:00:01Z"),
            (1_798_086_900, "2026-12-24T04:35:00Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc(secs), text);
        }
    }

    fn report() -> StreamReport {
        StreamReport {
            peer: PeerId::from_bytes([5; 32]),
            service: Some(Service::Rdp),
            reply: Some(Reply::Denied),
            outcome: None,
            datagrams: None,
            revoked: false,
        }
    }

    #[test]
    fn stream_lines_name_what_happened() {
        let mut r = report();
        assert_eq!(
            stream_line(&r, "P"),
            "stream peer=P service=rdp reply=Denied"
        );
        r.reply = Some(Reply::Ok);
        r.outcome = Some(RelayOutcome {
            to_peer: 10,
            from_peer: 20,
            end: RelayEnd::Clean,
        });
        assert_eq!(
            stream_line(&r, "P"),
            "stream peer=P service=rdp reply=Ok sent=10 received=20 end=Clean"
        );
        r.revoked = true;
        assert!(stream_line(&r, "P").starts_with("revoked peer=P service=rdp "));
        let mut none = report();
        (none.service, none.reply) = (None, None);
        assert_eq!(stream_line(&none, "P"), "stream peer=P service=- reply=-");
    }

    #[test]
    fn file_gets_timed_lines_and_rolls_over_once_at_the_limit() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-home")
            .join(format!("audit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("audit.log");
        let log = AuditFile::new(path.clone(), 64);
        log.append_at(0, "first");
        log.append_at(60, "second");
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            "1970-01-01T00:00:00Z first\n1970-01-01T00:01:00Z second\n"
        );
        // 상한(64바이트)에 닿기 전까지는 같은 파일 · 닿으면 .1로 넘기고 새로 시작한다.
        log.append_at(120, "third line that passes the limit");
        log.append_at(180, "fourth");
        let old = fs::read_to_string(dir.join("audit.log.1")).expect("rolled file");
        assert!(old.ends_with("third line that passes the limit\n"), "{old}");
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            "1970-01-01T00:03:00Z fourth\n"
        );
        // 쓸 수 없는 자리여도 멈추지 않는다.
        let bad = AuditFile::new(dir.join("no-such-dir").join("audit.log"), 64);
        bad.append_at(0, "lost");
        bad.append_at(0, "lost again");
        assert!(bad.failed.load(Ordering::Relaxed));
        let _ = fs::remove_dir_all(&dir);
    }
}
