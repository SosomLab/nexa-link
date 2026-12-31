//! 보호의 기본선은 끌 수 없다 — 시험으로 고정한다(DR-15 · docs/01 §7-1 · TODO T-38).
//!
//! 기본선 = ① 상호 인증 ② 종단 간 암호화 ③ 허용 목록 ④ loopback 한정. 옵션은 이 위에 더하는 것만 된다.
//! 여기서는 "끄는 길이 없다"를 본다(각각이 실제로 동작하는지는 터널 · 전송 · 실행 파일 시험이 본다):
//! - 설정 키 목록이 검토된 그대로다 — 키를 더하면 이 시험이 멈춰, 기본선을 건드리는지 보고 목록을 고치게 한다.
//! - 기본선을 끄려는 듯한 키는 없는 키라 아무것도 바꾸지 않는다.
//! - 받는 자리(로컬 리스너 · 소켓)와 제공 측이 붙는 대상은 코드에서 loopback으로만 만들어진다.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use nlink_agent::settings::{Settings, KEYS};

/// 검토를 마친 설정 키. 새 키를 더할 때: 그 키가 상호 인증 · 암호화 · 허용 목록 · loopback 한정을
/// 끄거나 느슨하게 만들 수 없는지 확인한 뒤 여기에 올린다.
const REVIEWED_KEYS: &[&str] = &[
    "quic.receive_window_bytes",
    "quic.max_streams",
    "quic.max_conns_per_peer",
    "acl.max_unknown_conns",
    "mem.reclaim_idle_secs",
    "path.policy",
    "path.direct_wait_secs",
    "path.repunch_grace_secs",
    "path.dial_back_secs",
    "relay.buf_bytes",
    "relay.bulk_bytes_per_sec",
    "tunnel.header_timeout_secs",
    "tunnel.target_connect_timeout_secs",
    "acl.recheck_secs",
    "acl.silent_deny",
    "acl.hours",
    "udp.flow_idle_secs",
    "udp.direct_guard",
    "udp.send_buffer_bytes",
    "local.port_tries",
    "connect.reconnect_max_secs",
    // 01-01 검토: 다시 걸기의 **때**만 당긴다(기본 꺼짐) — 누구에게 거는지 · 상호 인증 · 종단 간 암호화 ·
    // 허용 목록 · loopback 한정은 그대로다. 새로 내보내는 것이 없다(전송이 이미 아는 주소와 릴레이 상태만 본다).
    "connect.redial_on_change",
    "net.bind",
    "net.dial_back_bind",
    "net.external_addr",
    "net.relay",
    "net.relay_token",
    "net.relay_quic_port",
    // 12-27 검토: 상대를 찾는 릴레이를 하나 더할 뿐이다(기본 꺼짐 · 켠 사람에게만) — 상호 인증 · 종단 간
    // 암호화 · 허용 목록 · loopback 한정은 그대로다. 직접 정한 릴레이의 토큰은 공용 릴레이로 가지 않는다.
    "net.public_relay",
    "audit.file",
    "audit.max_bytes",
    "net.initial_mtu",
    "quic.stream_window_bytes",
    "quic.send_window_bytes",
    "quic.congestion",
    "quic.idle_timeout_secs",
];

#[test]
fn every_setting_key_has_been_reviewed_against_the_baseline() {
    let mut have: Vec<&str> = KEYS.iter().map(|k| k.key).collect();
    let mut want = REVIEWED_KEYS.to_vec();
    have.sort_unstable();
    want.sort_unstable();
    assert_eq!(
        have, want,
        "setting keys changed: review the new key against the protection baseline, then update REVIEWED_KEYS"
    );
}

#[test]
fn keys_that_would_switch_the_baseline_off_do_not_exist() {
    let text = "acl.enabled=false\nacl.allow_all=true\nauth.required=false\ntls.verify=off\n\
                encryption=off\nlocal.bind=0.0.0.0\nlisten.addr=0.0.0.0\ntarget.host=192.0.2.10\n";
    let (settings, unknown) =
        Settings::from_text(text).expect("unknown keys are reported, not fatal");
    assert_eq!(unknown.len(), 8, "{unknown:?}");
    assert_eq!(
        settings,
        Settings::default(),
        "an unknown key must change nothing"
    );
}

#[test]
fn the_allow_list_recheck_cannot_be_stretched_into_never() {
    // 회수가 열린 세션에 닿는 시간에는 상한이 있다(0 · 아주 큰 값으로 사실상 끄지 못한다).
    for bad in [
        "acl.recheck_secs=0",
        "acl.recheck_secs=3601",
        "acl.recheck_secs=never",
    ] {
        assert!(Settings::from_text(bad).is_err(), "{bad}");
    }
}

/// 시험 모듈을 뺀 소스(첫 `#[cfg(test)]` 앞까지).
fn production(src: &str) -> &str {
    src.split("#[cfg(test)]").next().unwrap_or(src)
}

#[test]
fn local_sockets_and_targets_are_built_from_loopback_only() {
    for (name, src) in [
        ("tunnel.rs", include_str!("../src/tunnel.rs")),
        ("udp.rs", include_str!("../src/udp.rs")),
        ("relay.rs", include_str!("../src/relay.rs")),
    ] {
        let code = production(src);
        for (n, line) in code.lines().enumerate() {
            let line_no = n + 1;
            let code_part = line.split("//").next().unwrap_or(line);
            // 받는 자리: 묶는 주소가 그 줄에서 LOCALHOST여야 한다.
            if code_part.contains("TcpListener::bind(") || code_part.contains("UdpSocket::bind(") {
                assert!(
                    code_part.contains("LOCALHOST"),
                    "{name}:{line_no} binds something other than loopback: {line}"
                );
            }
            // 어디에도 "모든 주소"가 없어야 한다.
            for wide in ["UNSPECIFIED", "0.0.0.0", "[::]"] {
                assert!(
                    !code_part.contains(wide),
                    "{name}:{line_no} mentions a non-loopback wildcard: {line}"
                );
            }
        }
    }
    // 제공 측이 붙는 대상: 주소는 한 곳에서 LOCALHOST + 서비스의 포트로만 만든다(요청은 서비스 이름만 고른다).
    let tunnel = production(include_str!("../src/tunnel.rs"));
    assert_eq!(
        tunnel.matches("TcpStream::connect(").count(),
        1,
        "the serving side must dial its target in exactly one place"
    );
    let dial = tunnel.find("TcpStream::connect(addr)").expect("dial site");
    let before = &tunnel[..dial];
    let built = before
        .rfind("let addr =")
        .expect("target address is built just before dialing");
    let stmt = &before[built..];
    assert!(
        stmt.contains("Ipv4Addr::LOCALHOST") && stmt.contains("target_port()"),
        "the target must be loopback + the service's own port: {}",
        stmt.lines().take(3).collect::<Vec<_>>().join(" ")
    );
}
