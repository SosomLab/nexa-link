//! 접속 안내 — 터널이 열린 뒤 OS 기본 원격 프로그램으로 붙는 법을 한 줄로 알려 준다(순수 함수 · 영어).
//!
//! 프로그램을 대신 띄우지는 않는다(사용자 화면에 창을 띄우는 일은 사용자가 고른다).

use std::net::SocketAddr;

use nlink_core::id::PeerId;
use nlink_core::service::Service;

use crate::home::OsKind;

pub(crate) use nlink_plat::open::connect_hint;

/// 터널의 로컬 포트를 여는 `.rdp` 파일 내용(원격 데스크톱 연결 · Windows App이 읽는 `키:형:값` 줄).
///
/// 주소만 적는다 — 계정 · 암호 · 화면 설정은 넣지 않는다(사용자가 원격 프로그램에서 정한다).
/// 줄 끝은 CRLF(Windows 프로그램이 만드는 형식).
pub(crate) fn rdp_file(local: SocketAddr) -> String {
    format!("full address:s:{}:{}\r\n", local.ip(), local.port())
}

/// 그 파일을 우리가 덮어써도 되는가 — 없거나, 우리가 쓴 것(loopback 주소 한 줄뿐)일 때만.
/// 사용자가 손본 `.rdp`(다른 줄이 있는 것)는 건드리지 않는다.
pub(crate) fn rdp_file_is_ours(existing: &str) -> bool {
    let mut lines = existing.lines().filter(|l| !l.trim().is_empty());
    match (lines.next(), lines.next()) {
        (Some(only), None) => only
            .strip_prefix("full address:s:")
            .and_then(|addr| addr.parse::<SocketAddr>().ok())
            .is_some_and(|addr| addr.ip().is_loopback()),
        (None, _) => true,
        _ => false,
    }
}

/// `ProxyCommand`의 한 칸. 두 겹을 지난다: ssh가 먼저 `%` 토큰을 풀고(`%h` · `%p` …) 그 결과를 셸로 돌린다.
///
/// - `%`는 언제나 `%%`로 쓴다 — 그대로 두면 경로 안의 `%h`가 호스트 이름으로 바뀐다.
/// - 안전한 글자만이면 그대로, 아니면 큰따옴표로 감싼다. 다만 큰따옴표 안에서도 셸이 푸는 글자(`$` ·
///   백틱 · `!`)가 있으면 **작은따옴표**로 감싼다(아무것도 풀지 않는다) — 붙여 넣은 줄이 경로에 든 글자로
///   다른 명령을 돌리지 못하게 한다.
/// - **Windows에서는 작은따옴표를 쓰지 않는다**: 거기서는 명령 프롬프트가 돌리는데 작은따옴표는 인용이
///   아니라서, 감싼 줄 알았던 `&`가 명령 구분이 된다. 큰따옴표 안에서는 `&`가 막히고 `$` · 백틱은 애초에
///   풀리지 않는다. (Windows의 ssh가 `ProxyCommand`를 실제로 어떻게 돌리는지는 실기로 확인하지 않았다.)
fn shell_word(text: &str, os: OsKind) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-:=+,@%".contains(c));
    let word = if plain {
        text.to_owned()
    } else if os != OsKind::Windows && text.contains(['$', '`', '!']) {
        format!("'{}'", text.replace('\'', "'\\''"))
    } else {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    };
    word.replace('%', "%%")
}

/// ssh 별칭으로 쓸 수 있는 이름인지(공백 · 와일드카드 · 부정 표시가 없어야 한다).
pub(crate) fn valid_ssh_alias(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// `~/.ssh/config`에 붙여 넣을 블록. `ssh <alias>`가 터널로 붙게 한다.
///
/// `HostKeyAlias`를 기기 ID로 고정한다 — 모든 터널이 같은 주소로 보여도 호스트 키가 기기별로 따로 기억된다.
pub(crate) fn ssh_config(
    alias: &str,
    exe: &str,
    peer: &PeerId,
    service: Service,
    extra_args: &[String],
    os: OsKind,
) -> String {
    let mut command = format!("{} proxy {peer} {service}", shell_word(exe, os));
    for arg in extra_args {
        command.push(' ');
        command.push_str(&shell_word(arg, os));
    }
    format!("Host {alias}\n    ProxyCommand {command}\n    HostKeyAlias nexa-link-{peer}\n")
}

/// 릴레이 상태를 알리는 줄. `true`면 다른 프로그램이 읽는 고정 줄(표준 출력), `false`면 사람이 읽는
/// 경고(표준 오류). 붙는 중에는 줄이 없다.
pub(crate) fn relay_line(url: &str, state: &nlink_iroh::RelayState) -> Option<(bool, String)> {
    use nlink_iroh::RelayState;
    // 까닭 · 오류 글은 릴레이(남의 서버)가 정한다 — 줄바꿈 같은 제어 문자로 가짜 줄을 만들지 못하게 한다.
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    match state {
        RelayState::Connecting => None,
        RelayState::Connected => Some((true, format!("relay ready {url}"))),
        RelayState::Displaced => Some((
            false,
            format!(
                "warning: relay {url} gave this device's place to another nexa-link program that uses the same identity (one identity gets one relay seat); peers cannot find this program through the relay until that one ends. On this PC that is another program running from this settings folder: run outgoing connections with another --home, or let the running 'expose' make them with 'nexa-link link'. If there is none, a copy of this identity (a copied settings folder or identity.key) is in use somewhere else: stop that copy, or if you cannot trust it, start from a new settings folder (--home; the first run creates a new identity there), have your peers allow the new device ID and revoke the old one"
            ),
        )),
        RelayState::Denied(reason) => {
            let reason = if reason.is_empty() {
                String::new()
            } else {
                format!(": {}", clean(reason))
            };
            Some((
                false,
                format!(
                    "warning: relay {url} refused this device{reason} (with a relay of your own: check net.relay_token, or have its operator allow the ID that 'nexa-link relay-id' prints); peers cannot find this device through it"
                ),
            ))
        }
        RelayState::Failed(error) => Some((
            false,
            format!(
                "warning: relay {url} is not reachable yet (retrying): {}",
                clean(error)
            ),
        )),
    }
}

/// 직접 경로를 못 만든 원인 후보를 사람이 읽을 줄로(DR-19 · docs/01 §4-5의 0단). 한 줄 = 원인 + 해 볼 것.
pub(crate) fn cause_lines(causes: &[nlink_core::diag::Cause]) -> Vec<&'static str> {
    use nlink_core::diag::Cause;
    causes
        .iter()
        .map(|cause| match cause {
            Cause::Offline => "this device has no network address besides loopback (not connected, or 'net.bind' is loopback-only)",
            Cause::NoWayToFindPeer => "there is no way to find the peer: no relay is set and no peer address was given (set 'net.relay' on both devices, or switch on 'net.public_relay' on both, or pass the peer's address)",
            Cause::RelayRefused => "the relay refused this device (with a relay of your own, check 'net.relay_token' or its allow list)",
            Cause::RelayUnreachable => "the relay cannot be reached from this network (it may be down, or this network blocks it; check 'net.relay')",
            Cause::RelaySeatTaken => "another nexa-link program using this device's identity took its place at the relay, so the relay delivers nothing to this one (on this PC: stop the other program that runs from this settings folder, or run this one with another --home; a running 'expose' can make the connection itself with 'nexa-link link'. If no such program runs here, a copy of this identity is in use somewhere else: stop that copy, or if you cannot trust it, start from a new settings folder, which gets a new identity, and have your peers allow the new device ID and revoke the old one)",
            Cause::RelayNotReady => "the relay was still connecting when the attempt ended (try again; 'path.direct_wait_secs' sets how long to wait)",
            Cause::PeerNotFound => "the relay is connected but the peer is not there (is 'nexa-link expose' running on the peer, with the same 'net.relay', or with 'net.public_relay' switched on there too?)",
            Cause::PeerAddrsUnreachable => "the peer did not answer at the address given (it may be off, the address may have changed, or UDP is blocked on the way)",
            Cause::NoRelay => "no relay is set: peers can reach this device only at an address you give them (set 'net.relay', or switch on 'net.public_relay', to let them find it)",
            Cause::PunchFailed => "the peer was found through the relay but no direct path could be opened: UDP is blocked on one side, or both sides are behind NATs that cannot be traversed (try a fixed 'net.bind' port with a port forward on the peer's router)",
        })
        .collect()
}

/// 제공 측(`expose`)에서 경로 문제로 연결을 끝냈을 때의 안내. 고칠 것이 이 PC 쪽에 있을 수 있는 경우만
/// 낸다. 이 줄은 허용 목록과 무관하게 불리므로(허용하지 않은 기기도 왔다가 끊긴다) 문구가 "허용한 기기라면"
/// 으로 한정한다. 직접 경로가 없다는 것만 말한다 — 릴레이로 만났는지 아예 경로가 없었는지는 여기서 모른다.
/// 접속 측이 먼저 포기해 닫은 경우에도 불린다(닫는 사유로 가린다 — tunnel.rs `note_peer_gave_up`).
/// 쓰던 경로를 잃은 것(`DirectLost` · `PathLost`)은 망이 흔들린 것이라 권할 설정이 없다.
pub(crate) fn serve_end_hint(reason: nlink_core::policy::EndReason) -> Option<&'static str> {
    use nlink_core::policy::EndReason;
    match reason {
        EndReason::NoDirectPath => Some("a device connected but no direct path to it could be opened, so the connection was closed (direct-only): UDP is blocked on one side, or both sides are behind NATs that cannot be traversed (if this is a device you allowed: on this PC try a fixed 'net.bind' port, a port forward on the router, and that address in 'net.external_addr')"),
        EndReason::NoPath | EndReason::DirectLost | EndReason::PathLost => None,
    }
}

/// `status`의 출력 — 줄마다 `이름 값…`(다른 프로그램도 읽을 수 있게 고정).
pub(crate) fn status_text(status: &nlink_core::control::Status) -> String {
    use nlink_core::wire::Kind;
    let mut out = format!(
        "id {}\nuptime {}\n",
        status.id,
        duration(status.uptime_secs)
    );
    if !status.version.is_empty() {
        out.push_str(&format!("version {}\n", status.version));
    }
    for r in &status.relays {
        out.push_str(&format!("relay {} {}\n", r.url, r.health.word()));
    }
    out.push_str(&format!("sessions {}\n", status.sessions.len()));
    for s in &status.sessions {
        let kind = match s.kind {
            Kind::Stream => "tcp",
            Kind::Datagram => "udp",
            // 되걸기 청은 세션이 아니다 — 등록부에 오르지 않는다.
            Kind::DialBack => "dial",
        };
        // UDP 세션은 마지막으로 보낸 결과를 덧붙인다(막혔으면 까닭이 되는 설정 키도).
        let udp = match s.udp_sending {
            Some(true) => " sending",
            Some(false) => " held (udp.direct_guard)",
            None => "",
        };
        out.push_str(&format!(
            "session {} {} {kind} {}{udp}\n",
            s.peer,
            s.service,
            duration(s.age_secs)
        ));
    }
    for link in &status.links {
        out.push_str(&link_line(link));
    }
    out
}

/// 링크 한 줄 — `link <기기 ID> <서비스> 127.0.0.1:<포트> <상태>`(`status` · `link`가 함께 쓴다).
pub(crate) fn link_line(link: &nlink_core::control::LinkInfo) -> String {
    format!(
        "link {} {} 127.0.0.1:{} {}\n",
        link.peer,
        link.service,
        link.port,
        link.state.word()
    )
}

/// 초를 사람이 읽는 길이로(큰 단위 둘까지): `45s` · `30m` · `1h59m` · `2d3h`.
pub(crate) fn duration(secs: u64) -> String {
    let parts = [
        (secs / 86_400, "d"),
        (secs % 86_400 / 3600, "h"),
        (secs % 3600 / 60, "m"),
        (secs % 60, "s"),
    ];
    let text: String = parts
        .iter()
        .skip_while(|(n, _)| *n == 0)
        .take(2)
        .filter(|(n, _)| *n != 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if text.is_empty() {
        "0s".to_owned()
    } else {
        text
    }
}

/// 기기 ID가 둘째 낱말인 줄(`allow` · `session` · `link` …)에 붙인 이름을 주석으로 단다 — `  # office`.
/// 줄의 앞부분은 그대로라 출력을 읽는 스크립트와 파일 형식이 깨지지 않는다. 이미 주석이 있으면 그 뒤에 잇는다.
/// 돌려주는 글은 **줄마다 줄바꿈으로 끝난다** — 이름이 하나도 없어도, 준 글의 끝에 줄바꿈이 없어도 그렇다
/// (부르는 쪽은 `print!`로 찍는다. 이름이 없을 때만 줄바꿈이 빠지면 여러 줄이 한 줄로 붙는다).
pub(crate) fn with_names(text: &str, names: &nlink_core::alias::Aliases) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let name = line
            .split_whitespace()
            .nth(1)
            .and_then(|word| word.parse::<nlink_core::id::PeerId>().ok())
            .and_then(|id| names.name_of(&id));
        out.push_str(line);
        match name {
            Some(name) if line.contains("  # ") => out.push_str(&format!(" · {name}")),
            Some(name) => out.push_str(&format!("  # {name}")),
            None => {}
        }
        out.push('\n');
    }
    out
}

/// 허용 목록의 한 줄에 `until=<유닉스 초>`가 있으면 남은 시간을 주석으로 붙인다.
pub(crate) fn with_expiry_note(line: &str, now: u64) -> String {
    let until = line
        .rsplit_once(" until=")
        .and_then(|(_, digits)| digits.parse::<u64>().ok());
    match until {
        None => line.to_owned(),
        Some(t) if now < t => format!("{line}  # expires in {}", duration(t - now)),
        Some(_) => format!("{line}  # expired"),
    }
}

#[cfg(test)]
mod name_tests {
    use nlink_core::alias::Aliases;
    use nlink_core::id::PeerId;

    /// 이름은 줄 끝의 주석으로만 붙는다 — 앞부분(전체 ID 포함)은 한 글자도 바뀌지 않는다.
    #[test]
    fn names_are_added_as_a_trailing_comment_and_nothing_else_changes() {
        let (a, b) = (PeerId::from_bytes([1; 32]), PeerId::from_bytes([2; 32]));
        let mut names = Aliases::new();
        assert_eq!(names.set("office", a), Ok(None));
        let text = format!(
            "id {b}\nsessions 1\nsession {a} rdp tcp 5s\nlink {b} vnc 127.0.0.1:15900 direct\n\
             allow {a} ssh until=9  # expires in 1m\n"
        );
        let named = super::with_names(&text, &names);
        assert_eq!(
            named,
            format!(
                "id {b}\nsessions 1\nsession {a} rdp tcp 5s  # office\nlink {b} vnc 127.0.0.1:15900 direct\n\
                 allow {a} ssh until=9  # expires in 1m · office\n"
            )
        );
        assert_eq!(super::with_names(&text, &Aliases::new()), text);
        // 줄바꿈 없는 한 줄을 줘도 줄바꿈으로 끝난다 — 이름이 있든 없든(여러 번 찍어도 줄이 붙지 않는다).
        let line = format!("allow {a} ssh");
        assert_eq!(
            super::with_names(&line, &Aliases::new()),
            format!("{line}\n")
        );
        assert_eq!(
            super::with_names(&line, &names),
            format!("{line}  # office\n")
        );
        assert_eq!(super::with_names("", &names), "");
    }
}

#[cfg(test)]
mod quoting_tests {
    use super::{shell_word, OsKind};

    #[test]
    fn proxy_command_words_survive_ssh_tokens_and_the_shell() {
        assert_eq!(
            shell_word("/usr/local/bin/nexa-link", OsKind::Xdg),
            "/usr/local/bin/nexa-link"
        );
        assert_eq!(
            shell_word("/opt/my tools/nexa-link", OsKind::Xdg),
            "\"/opt/my tools/nexa-link\""
        );
        // ssh가 푸는 % 토큰은 따옴표와 상관없이 두 번 쓴다.
        assert_eq!(
            shell_word("/opt/%h/nexa-link", OsKind::Xdg),
            "/opt/%%h/nexa-link"
        );
        assert_eq!(shell_word("/opt/a b/%p", OsKind::Xdg), "\"/opt/a b/%%p\"");
        // 큰따옴표 안에서도 셸이 푸는 글자는 작은따옴표로 — 명령 치환이 돌지 않는다.
        assert_eq!(shell_word("/opt/$(id)/x", OsKind::Xdg), "'/opt/$(id)/x'");
        assert_eq!(shell_word("/opt/`id`/x", OsKind::Xdg), "'/opt/`id`/x'");
        assert_eq!(
            shell_word("/opt/$HOME's/x", OsKind::Xdg),
            "'/opt/$HOME'\\''s/x'"
        );
        // Windows에서는 작은따옴표가 인용이 아니다 — 큰따옴표를 지킨다(& 가 명령 구분이 되지 않게).
        assert_eq!(
            shell_word("C:\\a$ & calc\\x.exe", OsKind::Windows),
            "\"C:\\\\a$ & calc\\\\x.exe\""
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rdp_file_points_at_the_local_port_and_only_ours_may_be_overwritten() {
        let local: SocketAddr = "127.0.0.1:13389".parse().expect("addr");
        let text = rdp_file(local);
        assert_eq!(text, "full address:s:127.0.0.1:13389\r\n");
        // 우리가 쓴 것 · 빈 파일은 덮어써도 된다.
        assert!(rdp_file_is_ours(&text));
        assert!(rdp_file_is_ours(""));
        assert!(rdp_file_is_ours("full address:s:127.0.0.1:13390\n\n"));
        // 사용자가 손본 것 · 다른 곳을 가리키는 것 · 다른 내용은 건드리지 않는다.
        assert!(!rdp_file_is_ours(&format!("{text}username:s:someone\r\n")));
        assert!(!rdp_file_is_ours("full address:s:192.0.2.10:3389\r\n"));
        assert!(!rdp_file_is_ours("full address:s:not-an-address\r\n"));
        assert!(!rdp_file_is_ours("screen mode id:i:2\r\n"));
    }

    fn at(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    #[test]
    fn every_named_service_has_a_hint_on_every_os() {
        for os in [OsKind::Windows, OsKind::MacOs, OsKind::Xdg] {
            for service in [Service::Rdp, Service::Vnc, Service::Ssh] {
                let hint = connect_hint(service, at(13390), os).expect("hint");
                assert!(hint.contains("13390"), "{hint}");
                assert!(hint.contains("127.0.0.1"), "{hint}");
            }
            assert_eq!(connect_hint(Service::Port(8080), at(8080), os), None);
        }
    }

    #[test]
    fn os_native_programs() {
        assert_eq!(
            connect_hint(Service::Rdp, at(13389), OsKind::Windows).as_deref(),
            Some("mstsc /v:127.0.0.1:13389")
        );
        assert_eq!(
            connect_hint(Service::Vnc, at(15900), OsKind::MacOs).as_deref(),
            Some("open vnc://127.0.0.1:15900")
        );
    }

    #[test]
    fn ssh_config_block() {
        let peer = PeerId::from_bytes([4; 32]);
        let block = ssh_config(
            "office",
            "/usr/local/bin/nexa-link",
            &peer,
            Service::Ssh,
            &[],
            OsKind::Xdg,
        );
        assert_eq!(
            block,
            format!("Host office\n    ProxyCommand /usr/local/bin/nexa-link proxy {peer} ssh\n    HostKeyAlias nexa-link-{peer}\n")
        );
    }

    #[test]
    fn ssh_config_quotes_awkward_paths_and_passes_extra_args() {
        let peer = PeerId::from_bytes([4; 32]);
        let extra = [
            "--home".to_owned(),
            "/Users/a b/nl".to_owned(),
            "--addr".to_owned(),
            "192.0.2.7:4000".to_owned(),
        ];
        let block = ssh_config(
            "pc",
            "C:\\Program Files\\Nexa Link\\nexa-link.exe",
            &peer,
            Service::Port(2222),
            &extra,
            OsKind::Xdg,
        );
        assert!(
            block.contains(
                "ProxyCommand \"C:\\\\Program Files\\\\Nexa Link\\\\nexa-link.exe\" proxy "
            ),
            "{block}"
        );
        assert!(
            block.contains(" tcp:2222 --home \"/Users/a b/nl\" --addr 192.0.2.7:4000\n"),
            "{block}"
        );
    }

    #[test]
    fn alias_rules() {
        for good in ["office", "pc-1", "home.lan_2"] {
            assert!(valid_ssh_alias(good), "{good}");
        }
        for bad in ["", "my pc", "*", "!x", "a?b", "한글"] {
            assert!(!valid_ssh_alias(bad), "{bad}");
        }
    }

    #[test]
    fn durations_read_in_two_units() {
        for (secs, text) in [
            (0, "0s"),
            (45, "45s"),
            (1800, "30m"),
            (7140, "1h59m"),
            (7200, "2h"),
            (3601, "1h"),
            (183_600, "2d3h"),
        ] {
            assert_eq!(duration(secs), text);
        }
    }

    #[test]
    fn expiry_note_is_a_comment_on_timed_lines_only() {
        assert_eq!(with_expiry_note("allow nlx rdp", 10), "allow nlx rdp");
        assert_eq!(
            with_expiry_note("allow nlx rdp until=3610", 10),
            "allow nlx rdp until=3610  # expires in 1h"
        );
        assert_eq!(
            with_expiry_note("allow nlx rdp until=10", 10),
            "allow nlx rdp until=10  # expired"
        );
        // 시계를 읽지 못한 경우(가장 먼 미래)에는 만료로 보인다.
        assert!(with_expiry_note("allow nlx rdp until=10", u64::MAX).ends_with("# expired"));
    }

    #[test]
    fn relay_lines_separate_the_fixed_line_from_warnings() {
        use nlink_iroh::RelayState;
        let url = "https://relay.example/";
        assert_eq!(relay_line(url, &RelayState::Connecting), None);
        // 자리를 내준 것은 경고(표준 오류)이고 할 일을 알려 준다 — 고정 줄 "relay ready"가 아니다.
        let (fixed, seat) = relay_line(url, &RelayState::Displaced).expect("line");
        assert!(!fixed && seat.starts_with("warning: relay https://relay.example/ gave"));
        assert!(seat.contains("--home") && seat.contains("nexa-link link"));
        // 이 PC에 그런 프로그램이 없을 때(신원의 사본이 다른 곳에서 쓰인다)의 할 일도 적는다.
        assert!(seat.contains("a copy of this identity") && seat.contains("revoke the old one"));
        assert_eq!(
            relay_line(url, &RelayState::Connected),
            Some((true, "relay ready https://relay.example/".to_owned()))
        );
        let (fixed, denied) =
            relay_line(url, &RelayState::Denied("bad token".to_owned())).expect("line");
        assert!(
            !fixed && denied.contains("refused this device: bad token ("),
            "{denied}"
        );
        let (_, bare) = relay_line(url, &RelayState::Denied(String::new())).expect("line");
        assert!(
            bare.contains("refused this device (with a relay of your own: check net.relay_token"),
            "{bare}"
        );
        let (fixed, failed) =
            relay_line(url, &RelayState::Failed("timeout".to_owned())).expect("line");
        assert!(
            !fixed && failed.ends_with("(retrying): timeout"),
            "{failed}"
        );
    }

    #[test]
    fn relay_text_cannot_forge_a_line() {
        use nlink_iroh::RelayState;
        for state in [
            RelayState::Denied("no\nrelay ready x".to_owned()),
            RelayState::Failed("x\r\nwarning: fake".to_owned()),
        ] {
            let (_, line) = relay_line("https://relay.example/", &state).expect("line");
            assert!(!line.contains(['\n', '\r']), "{line}");
        }
    }

    #[test]
    fn status_text_lists_relays_then_sessions() {
        use nlink_core::control::{RelayHealth, RelayInfo, SessionInfo, Status};
        use nlink_core::id::PeerId;
        use nlink_core::service::Service;
        use nlink_core::wire::Kind;
        let peer = PeerId::from_bytes([9; 32]);
        let mut status = Status {
            id: peer,
            uptime_secs: 3720,
            version: "0.1.0".to_owned(),
            relays: vec![RelayInfo {
                url: "https://relay.example/".to_owned(),
                health: RelayHealth::Refused,
            }],
            sessions: vec![SessionInfo {
                peer,
                service: Service::Rdp,
                kind: Kind::Datagram,
                age_secs: 65,
                udp_sending: None,
            }],
            links: Vec::new(),
        };
        let text = status_text(&status);
        assert_eq!(
            text,
            format!(
                "id {peer}\nuptime 1h2m\nversion 0.1.0\nrelay https://relay.example/ refused\nsessions 1\nsession {peer} rdp udp 1m5s\n"
            )
        );
        // UDP 세션이 한 번이라도 보냈으면 그 결과가 줄 끝에 붙는다.
        status.sessions[0].udp_sending = Some(true);
        assert!(
            status_text(&status).ends_with(" rdp udp 1m5s sending\n"),
            "{}",
            status_text(&status)
        );
        status.sessions[0].udp_sending = Some(false);
        assert!(
            status_text(&status).ends_with(" rdp udp 1m5s held (udp.direct_guard)\n"),
            "{}",
            status_text(&status)
        );
    }

    /// 링크는 세션 뒤에 한 줄씩 — 로컬 주소와 상태가 보인다.
    #[test]
    fn status_text_lists_links_after_sessions() {
        use nlink_core::control::{LinkInfo, LinkState, Status};
        use nlink_core::id::PeerId;
        use nlink_core::service::Service;
        let peer = PeerId::from_bytes([9; 32]);
        let status = Status {
            id: peer,
            uptime_secs: 5,
            version: String::new(),
            relays: Vec::new(),
            sessions: Vec::new(),
            links: vec![LinkInfo {
                peer,
                service: Service::Rdp,
                port: 13389,
                state: LinkState::Direct,
            }],
        };
        assert_eq!(
            status_text(&status),
            format!("id {peer}\nuptime 5s\nsessions 0\nlink {peer} rdp 127.0.0.1:13389 direct\n")
        );
    }

    /// 제공 측 안내는 "직접 경로를 못 만들었다"에만 붙고, 고칠 설정 키 이름을 담는다.
    #[test]
    fn serve_end_hint_only_for_no_direct_path() {
        use nlink_core::policy::EndReason;
        let hint = serve_end_hint(EndReason::NoDirectPath).expect("hint");
        for key in ["net.bind", "net.external_addr"] {
            assert!(hint.contains(key), "{hint}");
        }
        for reason in [
            EndReason::NoPath,
            EndReason::DirectLost,
            EndReason::PathLost,
        ] {
            assert_eq!(serve_end_hint(reason), None);
        }
    }
}
