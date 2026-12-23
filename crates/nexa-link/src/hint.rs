//! 접속 안내 — 터널이 열린 뒤 OS 기본 원격 프로그램으로 붙는 법을 한 줄로 알려 준다(순수 함수 · 영어).
//!
//! 프로그램을 대신 띄우지는 않는다(사용자 화면에 창을 띄우는 일은 사용자가 고른다).

use std::net::SocketAddr;

use nlink_core::service::Service;

use crate::home::OsKind;

/// `local`에 열린 `service`에 붙는 명령 한 줄. 정해진 프로그램이 없는 서비스는 `None`.
pub(crate) fn connect_hint(service: Service, local: SocketAddr, os: OsKind) -> Option<String> {
    let (ip, port) = (local.ip(), local.port());
    match (service, os) {
        (Service::Rdp, OsKind::Windows) => Some(format!("mstsc /v:{ip}:{port}")),
        (Service::Rdp, OsKind::MacOs) => Some(format!(
            "open 'rdp://full%20address=s:{ip}:{port}'  (needs the Windows App)"
        )),
        (Service::Rdp, OsKind::Xdg) => Some(format!("xfreerdp /v:{ip}:{port}")),
        (Service::Vnc, OsKind::MacOs) => Some(format!("open vnc://{ip}:{port}")),
        (Service::Vnc, OsKind::Windows | OsKind::Xdg) => {
            Some(format!("connect a VNC viewer to {ip}:{port}"))
        }
        (Service::Ssh, _) => Some(format!(
            "ssh -p {port} -o HostKeyAlias=nexa-link-{port} <user>@{ip}"
        )),
        (Service::Port(_), _) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
