//! 터널의 로컬 포트를 어떤 프로그램으로 여는지 — OS마다 다른 명령 한 줄(명령줄의 `hint:` 줄과 창이 함께 쓴다).
//! 안내만 한다 — 프로그램을 띄우지는 않는다.

use std::net::SocketAddr;

use nlink_core::service::Service;

use crate::home::OsKind;

/// `local`에 열린 `service`에 붙는 명령 한 줄. 정해진 프로그램이 없는 서비스는 `None`.
pub fn connect_hint(service: Service, local: SocketAddr, os: OsKind) -> Option<String> {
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
        (Service::Port(_) | Service::UdpPort(_), _) => None,
    }
}
