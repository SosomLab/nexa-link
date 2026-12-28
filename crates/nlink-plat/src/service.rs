//! 시스템 서비스(부팅할 때 · 로그인 전부터 도는 `expose --system`)를 등록 · 해제 · 확인한다.
//!
//! 설치본(.deb · .rpm · .pkg · install.cmd)이 하는 일과 같은 일을 명령줄에서 한다(`autostart --system
//! --enable` · `--disable` · `--state`). 등록과 해제는 관리자 권한이 있어야 한다 — 이 모듈은 권한을
//! 스스로 얻지 않는다(권한이 없으면 OS가 거절하고, 그 까닭을 그대로 알린다).
//!
//! | OS | 등록되는 것 | 정의 |
//! | --- | --- | --- |
//! | Linux | systemd 유닛 `nexa-link.service`(패키지의 것이 있으면 그것을 켠다) | [`autostart::system_definition`] |
//! | macOS | 역할 계정 `_nexalink` · `/opt/nexa-link/bin`의 프로그램 · LaunchDaemon | 설치본의 `account.sh`와 같은 차례 |
//! | Windows | 부팅 때 도는 작업 스케줄러 작업(SYSTEM) · 방화벽 규칙 · 관리자만 여는 설정 폴더 | `install.cmd`와 같은 차례 |

use std::path::Path;

use crate::autostart;
use crate::home::OsKind;
use crate::platform::background_command;

/// Linux: 우리가 쓰는 유닛 자리(패키지는 `/usr/lib/systemd/system`에 둔다).
const UNIT: &str = "/etc/systemd/system/nexa-link.service";
const PACKAGED_UNITS: [&str; 2] = [
    "/usr/lib/systemd/system/nexa-link.service",
    "/lib/systemd/system/nexa-link.service",
];
const UNIT_NAME: &str = "nexa-link.service";
/// 우리가 쓴 유닛의 첫 줄(남이 둔 파일을 덮어쓰거나 지우지 않는다).
const UNIT_OURS: &str = "# System service: starts at boot";

/// macOS: 정의 파일 · 프로그램이 놓이는 자리 · 설정 폴더(DR-22).
const MAC_PLIST: &str = "/Library/LaunchDaemons/com.sosomlab.nexa-link.system.plist";
const MAC_PROGRAM_DIR: &str = "/opt/nexa-link/bin";
const MAC_PROGRAM: &str = "/opt/nexa-link/bin/nexa-link";
const MAC_STATE: &str = "/Library/Application Support/nexa-link";
/// 역할 계정을 만드는 스크립트 — 설치본이 쓰는 것 그대로.
const MAC_ACCOUNT_SH: &str = include_str!("../../../packaging/macos/scripts/account.sh");

/// Windows: 작업 이름 · 방화벽 규칙 이름(`autostart --system`이 내는 정의와 같다).
pub const WINDOWS_TASK: &str = "Nexa Link (system)";
const WINDOWS_RULE: &str = "Nexa Link";

/// 권한이 없어 보일 때 덧붙이는 말.
fn admin_hint(os: OsKind) -> &'static str {
    match os {
        OsKind::Windows => "run this in an elevated Command Prompt (as administrator)",
        OsKind::MacOs | OsKind::Xdg => "run this with sudo",
    }
}

/// 명령 하나를 돌려 표준 출력을 받는다. 실패하면 표준 오류의 첫 줄을 까닭으로 돌려준다.
fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = background_command(Path::new(program))
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let said = if said.is_empty() {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("failed")
            .to_owned()
    } else {
        said.to_owned()
    };
    Err(format!("{program} {}: {}", args.join(" "), said.trim()))
}

/// 시스템 서비스가 등록돼 있는가(부팅 때 뜨게 돼 있는가). 권한 없이 볼 수 있다.
#[must_use]
pub fn is_registered(os: OsKind) -> bool {
    match os {
        OsKind::Xdg => {
            run("systemctl", &["is-enabled", UNIT_NAME]).is_ok_and(|out| out.trim() == "enabled")
        }
        OsKind::MacOs => Path::new(MAC_PLIST).is_file(),
        OsKind::Windows => run("schtasks", &["/Query", "/TN", WINDOWS_TASK]).is_ok(),
    }
}

/// 시스템 서비스를 등록하고 바로 띄운다. `exe` = 지금 도는 프로그램(절대 경로) · `args` = `expose` 뒤에
/// 붙일 인자(`--system`이 들어 있어야 한다). 돌려주는 것 = 서비스가 실제로 띄우는 프로그램의 경로.
///
/// # Errors
/// 권한이 없거나 OS의 등록 명령이 실패하면 그 까닭(영어 한 줄).
pub fn enable(os: OsKind, exe: &str, args: &[String]) -> Result<String, String> {
    let result = match os {
        OsKind::Xdg => enable_systemd(exe, args),
        OsKind::MacOs => enable_launchd(exe, args),
        OsKind::Windows => enable_task(exe, args),
    };
    result.map_err(|why| format!("{why} ({})", admin_hint(os)))
}

/// 시스템 서비스를 멈추고 등록을 지운다. 설정 폴더(기기 신원 · 허용 목록)는 그대로 둔다.
///
/// # Errors
/// 권한이 없거나 OS의 해제 명령이 실패하면 그 까닭.
pub fn disable(os: OsKind) -> Result<(), String> {
    let result = match os {
        OsKind::Xdg => disable_systemd(),
        OsKind::MacOs => disable_launchd(),
        OsKind::Windows => disable_task(),
    };
    result.map_err(|why| format!("{why} ({})", admin_hint(os)))
}

fn is_our_unit(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.starts_with(UNIT_OURS))
}

fn enable_systemd(exe: &str, args: &[String]) -> Result<String, String> {
    if !Path::new("/run/systemd/system").is_dir() {
        return Err("this system does not run systemd".to_owned());
    }
    let packaged = PACKAGED_UNITS.iter().any(|unit| Path::new(unit).is_file());
    if !packaged {
        if autostart::hidden_from_system_service(exe) {
            return Err(
                "this program is inside a home folder, which the service cannot see; copy it to \
                 /usr/local/bin and run it from there"
                    .to_owned(),
            );
        }
        let unit = Path::new(UNIT);
        if unit.exists() && !is_our_unit(unit) {
            return Err(format!("{UNIT} exists and was not written by nexa-link"));
        }
        let text = autostart::system_definition(OsKind::Xdg, exe, args);
        std::fs::write(unit, text).map_err(|e| format!("{UNIT}: {e}"))?;
    }
    run("systemctl", &["daemon-reload"])?;
    run("systemctl", &["enable", "--now", UNIT_NAME])?;
    Ok(if packaged {
        "the packaged service".to_owned()
    } else {
        exe.to_owned()
    })
}

fn disable_systemd() -> Result<(), String> {
    let unit = Path::new(UNIT);
    let known = unit.exists() || PACKAGED_UNITS.iter().any(|u| Path::new(u).is_file());
    if !known {
        return Ok(());
    }
    run("systemctl", &["disable", "--now", UNIT_NAME])?;
    if is_our_unit(unit) {
        std::fs::remove_file(unit).map_err(|e| format!("{UNIT}: {e}"))?;
        run("systemctl", &["daemon-reload"])?;
    }
    Ok(())
}

fn enable_launchd(exe: &str, args: &[String]) -> Result<String, String> {
    // 권한이 없으면 아무것도 건드리기 전에 그만둔다(계정 만들기가 반쯤 되다 마는 일이 없게).
    if run("/usr/bin/id", &["-u"])?.trim() != "0" {
        return Err("registering the system service needs root".to_owned());
    }
    // 1) 역할 계정(설치본과 같은 스크립트).
    run("/bin/sh", &["-c", MAC_ACCOUNT_SH, "account.sh", "create"])?;
    // 2) 프로그램을 root만 쓰는 자리에 둔다 — 서비스는 사용자가 바꿀 수 있는 자리의 것을 띄우지 않는다.
    if exe != MAC_PROGRAM {
        run(
            "/usr/bin/install",
            &[
                "-d",
                "-m",
                "755",
                "-o",
                "root",
                "-g",
                "wheel",
                "/opt/nexa-link",
                MAC_PROGRAM_DIR,
            ],
        )?;
        run(
            "/usr/bin/install",
            &["-m", "755", "-o", "root", "-g", "wheel", exe, MAC_PROGRAM],
        )?;
    }
    // 3) 설정 폴더는 역할 계정의 것(아직 root의 것일 때만 내용까지 넘긴다 — 설치본의 postinstall과 같다).
    let state = Path::new(MAC_STATE);
    if state.is_dir() && run("/usr/bin/stat", &["-f", "%Su", MAC_STATE])?.trim() == "root" {
        run("/usr/sbin/chown", &["-R", "_nexalink:_nexalink", MAC_STATE])?;
    }
    run(
        "/usr/bin/install",
        &[
            "-d",
            "-m",
            "700",
            "-o",
            "_nexalink",
            "-g",
            "_nexalink",
            MAC_STATE,
        ],
    )?;
    // 4) 정의(root:wheel 644) — 이미 떠 있던 것은 내리고 새 정의로 올린다.
    let _ = run(
        "/bin/launchctl",
        &["bootout", &format!("system/{}", autostart::SYSTEM_LABEL)],
    );
    let text = autostart::system_definition(OsKind::MacOs, MAC_PROGRAM, args);
    std::fs::write(MAC_PLIST, text).map_err(|e| format!("{MAC_PLIST}: {e}"))?;
    run("/usr/sbin/chown", &["root:wheel", MAC_PLIST])?;
    run("/bin/chmod", &["644", MAC_PLIST])?;
    run("/bin/launchctl", &["bootstrap", "system", MAC_PLIST])?;
    Ok(MAC_PROGRAM.to_owned())
}

fn disable_launchd() -> Result<(), String> {
    if !Path::new(MAC_PLIST).exists() {
        return Ok(());
    }
    if run("/usr/bin/id", &["-u"])?.trim() != "0" {
        return Err("removing the system service needs root".to_owned());
    }
    // 떠 있지 않으면 내리기는 실패한다 — 정의를 지우는 데는 상관없다.
    let _ = run(
        "/bin/launchctl",
        &["bootout", &format!("system/{}", autostart::SYSTEM_LABEL)],
    );
    std::fs::remove_file(MAC_PLIST).map_err(|e| format!("{MAC_PLIST}: {e}"))
}

fn enable_task(exe: &str, args: &[String]) -> Result<String, String> {
    let command = autostart::windows_task_command(exe, args).ok_or(
        "the program path or an option contains a character that cannot be written safely in a \
         scheduled task command",
    )?;
    // 1) 설정 폴더를 SYSTEM과 관리자만 열게 한다(남이 먼저 만들어 둔 폴더는 쓰지 않는다).
    run(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            autostart::WINDOWS_SAFE_FOLDER,
        ],
    )?;
    // 2) 부팅 때 도는 작업 · 방화벽 규칙 · 지금 띄우기.
    run(
        "schtasks",
        &[
            "/Create",
            "/TN",
            WINDOWS_TASK,
            "/SC",
            "ONSTART",
            "/RU",
            "SYSTEM",
            "/RL",
            "HIGHEST",
            "/F",
            "/TR",
            &command,
        ],
    )?;
    let _ = run(
        "netsh",
        &[
            "advfirewall",
            "firewall",
            "delete",
            "rule",
            &format!("name={WINDOWS_RULE}"),
        ],
    );
    run(
        "netsh",
        &[
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={WINDOWS_RULE}"),
            "dir=in",
            "action=allow",
            "protocol=UDP",
            &format!("program={exe}"),
        ],
    )?;
    run("schtasks", &["/Run", "/TN", WINDOWS_TASK])?;
    Ok(exe.to_owned())
}

fn disable_task() -> Result<(), String> {
    if run("schtasks", &["/Query", "/TN", WINDOWS_TASK]).is_err() {
        return Ok(());
    }
    // 돌고 있지 않으면 끝내기는 실패한다 — 지우는 데는 상관없다.
    let _ = run("schtasks", &["/End", "/TN", WINDOWS_TASK]);
    run("schtasks", &["/Delete", "/TN", WINDOWS_TASK, "/F"])?;
    let _ = run(
        "netsh",
        &[
            "advfirewall",
            "firewall",
            "delete",
            "rule",
            &format!("name={WINDOWS_RULE}"),
        ],
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_unit_we_wrote_is_ours() {
        let dir = std::env::temp_dir().join(format!("nlink-service-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("make dir");
        let ours = dir.join("ours.service");
        let theirs = dir.join("theirs.service");
        let text = autostart::system_definition(
            OsKind::Xdg,
            "/usr/local/bin/nexa-link",
            &["--system".to_owned()],
        );
        std::fs::write(&ours, text).expect("write");
        std::fs::write(&theirs, "[Unit]\nDescription=other\n").expect("write");
        assert!(is_our_unit(&ours));
        assert!(!is_our_unit(&theirs));
        assert!(!is_our_unit(&dir.join("missing.service")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_account_script_is_the_installer_one_and_takes_create() {
        assert!(MAC_ACCOUNT_SH.contains("NAME=_nexalink"));
        assert!(MAC_ACCOUNT_SH.contains("create)"));
        // `sh -c <스크립트> <이름> create`로 돌린다 — 스크립트가 제 자리($0)의 다른 파일에 기대면 안 된다.
        assert!(!MAC_ACCOUNT_SH.contains("dirname"));
    }
}
