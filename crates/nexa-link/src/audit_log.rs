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

/// 거절 기록을 1분에 이만큼까지만 남긴다. 허용되지 않은 기기는 요청을 얼마든지 되풀이할 수 있어,
/// 그대로 다 적으면 거절 줄이 파일을 돌려 앞선 접속 기록을 밀어낸다. 넘친 수는 다음 분에 한 줄로 남는다.
pub(crate) const REFUSALS_PER_MINUTE: u32 = 20;

/// 경로 줄(`path …` · `path ended …`)을 1분에 이만큼까지만 남긴다. 경로 줄은 **허용 목록에 없는 기기도**
/// 연결을 맺고 끊는 것만으로 만들 수 있다 — 거절 줄과 같은 까닭으로 묶되, 거절이 몰려도 경로 줄이
/// 밀리지 않게 창을 따로 둔다. 세션 줄(`stream … reply=Ok`)은 어느 쪽에도 걸리지 않는다.
pub(crate) const PATH_LINES_PER_MINUTE: u32 = 40;

/// 줄의 속도 제한(분 단위 창 · 순수 계산).
#[derive(Debug, Default)]
pub(crate) struct LineLimit {
    minute: u64,
    written: u32,
    suppressed: u64,
}

/// 한 종류의 줄에 거는 속도 제한 — 상한 · 넘친 것을 알리는 글과 함께 묶은 것. 파일과 화면(표준 오류)이
/// 각각 하나씩 가진다(화면만 켜 둔 실행에서도 터미널 · 서비스 로그가 넘치지 않게).
#[derive(Debug)]
pub(crate) struct Limited {
    state: std::sync::Mutex<LineLimit>,
    max: u32,
    what: &'static str,
}

impl Limited {
    pub(crate) const fn refusals() -> Self {
        Self::new(REFUSALS_PER_MINUTE, "refusals")
    }

    pub(crate) const fn paths() -> Self {
        Self::new(PATH_LINES_PER_MINUTE, "path lines")
    }

    const fn new(max: u32, what: &'static str) -> Self {
        Self {
            state: std::sync::Mutex::new(LineLimit {
                minute: 0,
                written: 0,
                suppressed: 0,
            }),
            max,
            what,
        }
    }

    /// 지금 줄 하나를 적어도 되는가 + 앞 창에서 넘친 것이 있으면 그것을 알리는 줄.
    pub(crate) fn admit(&self, now: u64) -> (bool, Option<String>) {
        // 잠금이 깨졌어도(다른 스레드의 패닉) 기록은 이어 간다.
        let (write, carried) = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .admit(now, self.max);
        let note =
            carried.map(|count| format!("{} suppressed count={count} (rate limit)", self.what));
        (write, note)
    }
}

impl LineLimit {
    /// 지금(`now` 유닉스 초) 줄 하나를 적어도 되는가(1분에 `max`줄). 창이 바뀌었고 앞 창에서 넘친 것이
    /// 있으면 그 수를 함께 돌려준다(한 줄로 남기라는 뜻).
    pub(crate) fn admit(&mut self, now: u64, max: u32) -> (bool, Option<u64>) {
        let mut carried = None;
        if now / 60 != self.minute {
            self.minute = now / 60;
            self.written = 0;
            carried = (self.suppressed > 0).then_some(self.suppressed);
            self.suppressed = 0;
        }
        if self.written < max {
            self.written += 1;
            (true, carried)
        } else {
            self.suppressed += 1;
            (false, carried)
        }
    }
}

/// 스트림 보고가 "거절"인가(들어오지 못한 요청) — 속도 제한의 대상.
pub(crate) fn is_refusal(r: &StreamReport) -> bool {
    !r.revoked && r.outcome.is_none() && r.datagrams.is_none()
}

/// 기록 파일 — 한 줄씩 덧붙인다. 크기가 상한에 닿으면 `<파일>.1`로 넘기고 새로 시작한다(한 세대만
/// 남긴다 — 디스크를 끝없이 쓰지 않는다).
#[derive(Debug)]
pub(crate) struct AuditFile {
    path: PathBuf,
    max_bytes: u64,
    /// 쓰기에 실패한 상태 — 경고는 실패가 시작될 때 한 번만 낸다.
    failed: AtomicBool,
    refusals: Limited,
    paths: Limited,
}

impl AuditFile {
    pub(crate) fn new(path: PathBuf, max_bytes: u64) -> Self {
        Self {
            path,
            max_bytes,
            failed: AtomicBool::new(false),
            refusals: Limited::refusals(),
            paths: Limited::paths(),
        }
    }

    /// 거절 줄을 덧붙인다 — 1분에 [`REFUSALS_PER_MINUTE`]줄까지. 넘친 것은 세어 두었다가 한 줄로 남긴다.
    pub(crate) fn append_refusal(&self, line: &str) {
        self.append_refusal_at(nlink_core::acl::unix_now(), line);
    }

    fn append_refusal_at(&self, now: u64, line: &str) {
        self.append_limited_at(&self.refusals, now, line);
    }

    /// 경로 줄을 덧붙인다 — 1분에 [`PATH_LINES_PER_MINUTE`]줄까지.
    pub(crate) fn append_path(&self, line: &str) {
        self.append_limited_at(&self.paths, nlink_core::acl::unix_now(), line);
    }

    fn append_limited_at(&self, limit: &Limited, now: u64, line: &str) {
        let (write, note) = limit.admit(now);
        if let Some(note) = note {
            self.append_at(now, &note);
        }
        if write {
            self.append_at(now, line);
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
            // 넘기지 못해도(다른 프로그램이 파일을 열어 둠 등) 기록은 잃지 않는다 — 같은 파일에 이어 쓴다.
            let _ = fs::rename(&self.path, old);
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
        // 거절 줄은 1분에 정해진 수까지만 — 넘친 수는 다음 분에 한 줄로.
        let flood = AuditFile::new(dir.join("flood.log"), 1 << 20);
        for _ in 0..REFUSALS_PER_MINUTE + 30 {
            flood.append_refusal_at(600, "stream peer=X service=rdp reply=Denied");
        }
        flood.append_at(
            601,
            "stream peer=Y service=rdp reply=Ok sent=1 received=1 end=Clean",
        );
        flood.append_refusal_at(660, "stream peer=X service=rdp reply=Denied");
        let text = fs::read_to_string(dir.join("flood.log")).expect("read");
        assert_eq!(
            text.matches("reply=Denied").count(),
            REFUSALS_PER_MINUTE as usize + 1,
            "{text}"
        );
        assert!(text.contains("refusals suppressed count=30 "), "{text}");
        assert!(text.contains("peer=Y"), "sessions are never rate-limited");
        // 경로 줄은 창이 따로다 — 거절이 몰린 분에도 적히고, 제 상한을 넘으면 세어 두었다가 알린다.
        for _ in 0..PATH_LINES_PER_MINUTE + 5 {
            flood.append_limited_at(&flood.paths, 600, "path direct peer=Z");
        }
        flood.append_limited_at(&flood.paths, 660, "path ended peer=Z reason=DirectLost");
        let text = fs::read_to_string(dir.join("flood.log")).expect("read");
        assert_eq!(
            text.matches("path direct").count(),
            PATH_LINES_PER_MINUTE as usize,
            "{text}"
        );
        assert!(text.contains("path lines suppressed count=5 "), "{text}");
        assert!(text.contains("path ended peer=Z"), "{text}");
        // 넘길 수 없으면(.1 자리에 폴더가 있다) 같은 파일에 이어 쓴다 — 줄을 잃지 않는다.
        fs::remove_file(dir.join("audit.log.1")).expect("remove rolled file");
        fs::create_dir(dir.join("audit.log.1")).expect("block the roll");
        log.append_at(
            240,
            "fifth line that passes the limit again, well past sixty-four bytes",
        );
        log.append_at(300, "sixth");
        let kept = fs::read_to_string(&path).expect("read");
        assert!(
            kept.contains(" fourth\n") && kept.ends_with(" sixth\n"),
            "{kept}"
        );
        // 쓸 수 없는 자리여도 멈추지 않는다.
        let bad = AuditFile::new(dir.join("no-such-dir").join("audit.log"), 64);
        bad.append_at(0, "lost");
        bad.append_at(0, "lost again");
        assert!(bad.failed.load(Ordering::Relaxed));
        let _ = fs::remove_dir_all(&dir);
    }
}
