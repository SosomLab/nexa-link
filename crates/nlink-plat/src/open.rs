//! 터널의 로컬 포트를 어떤 프로그램으로 여는지 — OS마다 다른 명령 한 줄(명령줄의 `hint:` 줄과 창이 함께 쓴다).
//! `connect_hint`는 안내만 하고, `open`은 OS가 정해 둔 프로그램이 있는 조합만 실제로 띄운다.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use nlink_core::service::Service;

use crate::home::OsKind;

/// `local`에 열린 `service`에 붙는 명령 한 줄. 정해진 프로그램이 없는 서비스는 `None`.
pub fn connect_hint(service: Service, local: SocketAddr, os: OsKind) -> Option<String> {
    let (ip, port) = (local.ip(), local.port());
    match (service, os) {
        (Service::Rdp, OsKind::Windows) => Some(format!("mstsc /v:{ip}:{port}")),
        (Service::Rdp, OsKind::MacOs) => Some(format!(
            "open '{}'  (needs the Windows App)",
            mac_rdp_url(local)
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

/// macOS에서 RDP를 여는 주소. 주소와 포트 사이의 콜론은 `%3A`로 적는다 — 그대로 두면 macOS가 URL로 읽지
/// 못해 `open`이 "Unable to interpret … as a path or URL"로 끝난다(0.2.3까지의 안내 줄이 그랬다 · T-91).
fn mac_rdp_url(local: SocketAddr) -> String {
    let ip = local.ip().to_string().replace(':', "%3A");
    format!("rdp://full%20address=s%3A{ip}%3A{}", local.port())
}

/// `local`에 열린 `service`를 여는 프로그램과 인자 — OS가 정해 둔 프로그램이 있는 조합만(`None` = 없다).
/// 프로그램은 절대 경로로만 가리킨다(PATH의 같은 이름을 띄우지 않게). `system_root` = Windows의 `%SystemRoot%`.
///
/// - Windows · RDP = `mstsc`. macOS · RDP = `open rdp://…`(Windows App이 있어야 열린다) · 화면 공유 = `open vnc://…`.
/// - SSH는 사용자 이름과 터미널이 필요하고, Linux와 Windows의 VNC는 정해진 프로그램이 없다 — 안내 줄만 낸다.
pub fn open_command(
    service: Service,
    local: SocketAddr,
    os: OsKind,
    system_root: Option<&str>,
) -> Option<(PathBuf, Vec<String>)> {
    let (ip, port) = (local.ip(), local.port());
    let mac_open = || PathBuf::from("/usr/bin/open");
    match (service, os) {
        (Service::Rdp, OsKind::Windows) => Some((
            PathBuf::from(
                system_root
                    .filter(|r| !r.is_empty())
                    .unwrap_or(r"C:\Windows"),
            )
            .join("System32")
            .join("mstsc.exe"),
            vec![format!("/v:{ip}:{port}")],
        )),
        (Service::Rdp, OsKind::MacOs) => Some((mac_open(), vec![mac_rdp_url(local)])),
        (Service::Vnc, OsKind::MacOs) => Some((mac_open(), vec![format!("vnc://{ip}:{port}")])),
        _ => None,
    }
}

/// 파일을 OS가 그 형식에 이어 둔 프로그램으로 여는 명령(순수 · 프로그램은 절대 경로로만 — PATH의 같은 이름을 띄우지 않는다).
/// Windows = `explorer.exe`(GUI 프로그램 — 콘솔을 띄우지 않는다 · `cmd /C start`를 쓰지 않는다) · macOS = `open` ·
/// 그 밖 = `xdg-open`.
pub fn file_command(file: &Path, os: OsKind, system_root: Option<&str>) -> (PathBuf, Vec<String>) {
    let program = match os {
        OsKind::Windows => PathBuf::from(
            system_root
                .filter(|r| !r.is_empty())
                .unwrap_or(r"C:\Windows"),
        )
        .join("explorer.exe"),
        OsKind::MacOs => PathBuf::from("/usr/bin/open"),
        OsKind::Xdg => PathBuf::from("/usr/bin/xdg-open"),
    };
    (program, vec![file.display().to_string()])
}

/// 파일을 OS가 이어 둔 프로그램으로 연다(콘솔 창 없이 — 깔때기 `background_command`). 띄우지 못하면 까닭을
/// 돌려준다(부른 쪽이 파일의 자리를 알려 손으로 열게 한다).
///
/// macOS의 `open`은 넘겨주고 곧 끝나므로 끝 코드를 본다. `explorer.exe`는 잘 열고도 0이 아닌 값으로 끝나고
/// `xdg-open`은 프로그램이 닫힐 때까지 돌 수 있어, 둘은 띄우기만 한다.
pub fn open_file(file: &Path, os: OsKind) -> Result<(), String> {
    let root = std::env::var("SystemRoot").ok();
    let (program, args) = file_command(file, os, root.as_deref());
    let mut command = crate::platform::background_command(&program);
    command.args(&args);
    let shown = program.display();
    if os == OsKind::MacOs {
        let status = command.status().map_err(|e| format!("{shown}: {e}"))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("{shown} could not open {}", file.display()))
        };
    }
    let mut child = command.spawn().map_err(|e| format!("{shown}: {e}"))?;
    // 띄운 프로그램(`xdg-open` · `explorer.exe`)은 넘겨주고 곧 끝난다 — 끝을 거둬 주지 않으면 유닉스에서는
    // 끝난 프로세스가 이 프로그램이 끝날 때까지 표에 남는다. 기다리는 스레드 하나가 거둔다(끝 코드는 쓰지 않는다 —
    // `xdg-open`의 끝 코드는 데스크톱마다 달라 까닭을 단정할 수 없다). 스레드를 못 만들면 거두지 않을 뿐이다.
    let _ = std::thread::Builder::new()
        .name("nlink-open-reap".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

/// `local`에 열린 `service`를 OS의 기본 원격 프로그램으로 연다(콘솔 창 없이 — 깔때기 `background_command`).
/// 정해진 프로그램이 없는 조합은 `Err`에 손으로 할 일(안내 줄)을 담는다.
///
/// macOS의 `open`은 넘겨주고 곧 끝나므로 끝 코드를 본다(그 주소를 여는 앱이 없으면 실패한다). Windows의
/// `mstsc`는 창이 닫힐 때까지 돌므로 띄우기만 한다.
pub fn open(service: Service, local: SocketAddr, os: OsKind) -> Result<(), String> {
    let root = std::env::var("SystemRoot").ok();
    let Some((program, args)) = open_command(service, local, os, root.as_deref()) else {
        return Err(match connect_hint(service, local, os) {
            Some(hint) => format!("no program to open {service} with on this OS; by hand: {hint}"),
            None => format!("no program to open {service} with; it is at {local}"),
        });
    };
    let mut command = crate::platform::background_command(&program);
    command.args(&args);
    let shown = program.display();
    if os == OsKind::MacOs {
        let status = command.status().map_err(|e| format!("{shown}: {e}"))?;
        if !status.success() {
            // 끝 코드만으로는 까닭을 알 수 없다 — 단정하지 않는다.
            let guess = match service {
                Service::Rdp => " (is the Windows App installed?)",
                _ => "",
            };
            return Err(format!("{shown} could not open {}{guess}", args.join(" ")));
        }
        return Ok(());
    }
    command
        .spawn()
        .map(drop)
        .map_err(|e| format!("{shown}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 13389))
    }

    #[test]
    fn only_pairs_with_an_os_program_are_opened_and_by_absolute_path() {
        let (program, args) =
            open_command(Service::Rdp, local(), OsKind::Windows, Some(r"D:\Win")).unwrap();
        assert_eq!(
            program,
            PathBuf::from(r"D:\Win").join("System32").join("mstsc.exe")
        );
        assert_eq!(args, ["/v:127.0.0.1:13389"]);
        // %SystemRoot%가 없거나 비면 기본 자리.
        for root in [None, Some("")] {
            let (program, _) = open_command(Service::Rdp, local(), OsKind::Windows, root).unwrap();
            assert!(program.starts_with(r"C:\Windows"), "{program:?}");
        }
        let (program, args) = open_command(Service::Rdp, local(), OsKind::MacOs, None).unwrap();
        assert_eq!(program, PathBuf::from("/usr/bin/open"));
        // 콜론은 %3A로(그대로면 macOS가 URL로 읽지 못한다) — 안내 줄도 같은 주소를 쓴다.
        assert_eq!(args, ["rdp://full%20address=s%3A127.0.0.1%3A13389"]);
        let hint = connect_hint(Service::Rdp, local(), OsKind::MacOs).unwrap();
        assert!(hint.starts_with(&format!("open '{}'", args[0])), "{hint}");
        let v6 = SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 13389));
        assert!(!mac_rdp_url(v6)["rdp://".len()..].contains(':'));
        let (_, args) = open_command(Service::Vnc, local(), OsKind::MacOs, None).unwrap();
        assert_eq!(args, ["vnc://127.0.0.1:13389"]);
        // 정해진 프로그램이 없는 조합 — 띄우지 않는다.
        for (service, os) in [
            (Service::Ssh, OsKind::Windows),
            (Service::Ssh, OsKind::MacOs),
            (Service::Ssh, OsKind::Xdg),
            (Service::Vnc, OsKind::Windows),
            (Service::Vnc, OsKind::Xdg),
            (Service::Rdp, OsKind::Xdg),
            (Service::Port(9000), OsKind::MacOs),
            (Service::UdpPort(9000), OsKind::Windows),
        ] {
            assert_eq!(
                open_command(service, local(), os, None),
                None,
                "{service} {os:?}"
            );
        }
    }

    #[test]
    fn a_file_is_opened_by_the_os_program_named_by_its_full_path() {
        let file = Path::new("some folder").join("ui.json");
        let shown = file.display().to_string();
        let (program, args) = file_command(&file, OsKind::Windows, Some(r"D:\Win"));
        assert_eq!(program, Path::new(r"D:\Win").join("explorer.exe"));
        // 경로는 인자 하나다(빈칸이 있어도 나뉘지 않는다 · 셸을 거치지 않는다).
        assert_eq!(args, std::slice::from_ref(&shown));
        let (program, _) = file_command(&file, OsKind::Windows, None);
        assert_eq!(program, Path::new(r"C:\Windows").join("explorer.exe"));
        assert_eq!(
            file_command(&file, OsKind::MacOs, None),
            (PathBuf::from("/usr/bin/open"), vec![shown.clone()])
        );
        assert_eq!(
            file_command(&file, OsKind::Xdg, None),
            (PathBuf::from("/usr/bin/xdg-open"), vec![shown])
        );
    }

    #[test]
    fn a_pair_without_a_program_says_what_to_do_by_hand() {
        let err = open(Service::Ssh, local(), OsKind::Xdg).unwrap_err();
        assert!(err.contains("by hand: ssh -p 13389"), "{err}");
        let err = open(Service::Port(9000), local(), OsKind::Xdg).unwrap_err();
        assert!(err.contains("127.0.0.1:13389"), "{err}");
    }
}
