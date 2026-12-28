//! 시스템 서비스(부팅할 때 · 로그인 전부터 도는 `expose --system`)를 등록 · 해제 · 확인한다.
//!
//! 설치본(.deb · .rpm · .pkg · install.cmd)이 하는 일과 같은 일을 명령줄에서 한다(`autostart --system
//! --enable` · `--disable` · `--state`). 등록과 해제는 관리자 권한이 있어야 한다 — 이 모듈은 권한을
//! 스스로 얻지 않고, 권한이 없으면 아무것도 건드리기 전에 그만둔다.
//!
//! | OS | 등록되는 것 | 서비스가 띄우는 프로그램 |
//! | --- | --- | --- |
//! | Linux | systemd 유닛 `nexa-link.service`(패키지의 것이 있으면 그것을 켠다) | 지금 이 프로그램 — root만 바꿀 수 있는 자리일 때만 |
//! | macOS | 역할 계정 `_nexalink` · LaunchDaemon(설치본의 `account.sh`와 같은 차례) | `/opt/nexa-link/bin`의 사본(root:wheel) |
//! | Windows | 부팅 작업(SYSTEM) · 방화벽 규칙 · 관리자만 여는 설정 폴더(`install.cmd`와 같은 차례) | `%ProgramFiles%\Nexa Link`의 사본 |
//!
//! 서비스는 일반 사용자가 바꿀 수 있는 자리의 프로그램을 띄우지 않는다 — 그 프로그램이 다음 부팅에
//! 서비스의 권한(Windows = SYSTEM)으로 돌기 때문이다. OS 명령은 절대 경로로만 띄운다(Windows는 이름만
//! 주면 지금 실행 파일 옆의 같은 이름을 먼저 찾는다).

use std::path::{Path, PathBuf};
use std::time::Duration;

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

/// Windows: 작업 이름 · 방화벽 규칙 이름 · 프로그램 폴더(`install.cmd`와 같다).
pub const WINDOWS_TASK: &str = "Nexa Link (system)";
const WINDOWS_RULE: &str = "Nexa Link";
const WINDOWS_PROGRAM_FOLDER: &str = "Nexa Link";

/// Windows의 무결성 수준 표식: 높음(관리자 권한으로 띄운 것) · 시스템.
const HIGH_INTEGRITY: &str = "S-1-16-12288";
const SYSTEM_INTEGRITY: &str = "S-1-16-16384";

/// 앞 것이 내려가기를 기다리는 횟수 · 간격(합쳐 5초).
const SETTLE_TRIES: u32 = 25;
const SETTLE_WAIT: Duration = Duration::from_millis(200);

/// 권한이 없을 때 덧붙이는 말.
fn admin_hint(os: OsKind) -> &'static str {
    match os {
        OsKind::Windows => "run this in an elevated Command Prompt (as administrator)",
        OsKind::MacOs | OsKind::Xdg => "run this with sudo",
    }
}

/// Windows의 시스템 프로그램(절대 경로). `SystemRoot`가 없으면 기본 자리.
fn win(tool: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
    match tool {
        "powershell" => format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
        _ => format!("{root}\\System32\\{tool}.exe"),
    }
}

/// `systemctl`의 절대 경로(배포판마다 `/usr/bin` 또는 `/bin`).
fn systemctl() -> &'static str {
    if Path::new("/usr/bin/systemctl").is_file() {
        "/usr/bin/systemctl"
    } else {
        "/bin/systemctl"
    }
}

/// 오류 글에 적을 인자 — 긴 것(스크립트 전문)은 앞만 남긴다.
fn brief(arg: &str) -> String {
    const KEEP: usize = 40;
    let line = arg.lines().next().unwrap_or("");
    if line.chars().count() > KEEP || line.len() < arg.len() {
        let head: String = line.chars().take(KEEP).collect();
        format!("{head}…")
    } else {
        line.to_owned()
    }
}

/// 명령 하나를 돌려 표준 출력을 받는다. 실패하면 표준 오류(없으면 표준 출력)의 첫 줄을 까닭으로 돌려준다.
fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = background_command(Path::new(program))
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    if out.status.success() {
        return Ok(stdout.into_owned());
    }
    let said = stderr
        .lines()
        .chain(stdout.lines())
        .find(|l| !l.trim().is_empty())
        .unwrap_or("failed");
    let shown: Vec<String> = args.iter().take(3).map(|a| brief(a)).collect();
    Err(format!("{program} {}: {}", shown.join(" "), said.trim()))
}

/// 지금 관리자 권한으로 돌고 있는가.
fn is_admin(os: OsKind) -> bool {
    match os {
        // 이 프로세스가 든 묶음에 "높은 무결성"이나 "시스템" 표식이 있는가 — 번호(SID)라 표시 언어에 기대지
        // 않고, 서버 서비스가 꺼져 있어도 된다.
        OsKind::Windows => run(&win("whoami"), &["/groups"])
            .is_ok_and(|out| out.contains(HIGH_INTEGRITY) || out.contains(SYSTEM_INTEGRITY)),
        OsKind::MacOs | OsKind::Xdg => {
            run("/usr/bin/id", &["-u"]).is_ok_and(|out| out.trim() == "0")
        }
    }
}

/// 시스템 서비스가 등록돼 있는가(부팅 때 뜨게 돼 있는가).
///
/// # Errors
/// 권한이 없어 알 수 없으면 그 까닭(Windows의 일반 사용자는 SYSTEM의 작업을 보지 못할 수 있다).
pub fn state(os: OsKind) -> Result<bool, String> {
    match os {
        OsKind::Xdg => {
            Ok(run(systemctl(), &["is-enabled", UNIT_NAME])
                .is_ok_and(|out| out.trim() == "enabled"))
        }
        OsKind::MacOs => Ok(Path::new(MAC_PLIST).is_file()),
        OsKind::Windows => {
            if run(&win("schtasks"), &["/Query", "/TN", WINDOWS_TASK]).is_ok() {
                Ok(true)
            } else if is_admin(os) {
                Ok(false)
            } else {
                Err("cannot tell without an administrator (the task belongs to SYSTEM)".to_owned())
            }
        }
    }
}

/// 등록한 결과: 서비스가 띄우는 프로그램과, 사용자가 알아야 할 말(있으면).
#[derive(Debug, PartialEq, Eq)]
pub struct Enabled {
    pub program: String,
    pub notes: Vec<String>,
}

/// 시스템 서비스를 등록하고 (다시) 띄운다. `exe` = 지금 도는 프로그램(절대 경로) · `args` = `expose` 뒤에
/// 붙일 인자(`--system`이 들어 있어야 한다).
///
/// # Errors
/// 권한이 없거나, 프로그램이 서비스로 띄우기에 안전한 자리에 있지 않거나, OS의 등록 명령이 실패하면
/// 그 까닭(영어 한 줄).
pub fn enable(os: OsKind, exe: &str, args: &[String]) -> Result<Enabled, String> {
    if !is_admin(os) {
        return Err(format!(
            "registering the system service needs an administrator ({})",
            admin_hint(os)
        ));
    }
    // 링크로 불렸으면 실제 파일을 본다(같은 파일을 제자리에 복사하려 들지 않게 · 소유자 검사도 실제 자리로).
    let real = std::fs::canonicalize(exe).map_err(|e| format!("{exe}: {e}"))?;
    let real = real
        .to_str()
        .ok_or("this program's path is not valid UTF-8")?;
    match os {
        OsKind::Xdg => enable_systemd(real, args),
        OsKind::MacOs => enable_launchd(real, args),
        OsKind::Windows => enable_task(real, args),
    }
}

/// 시스템 서비스를 멈추고 등록을 지운다. 설정 폴더(기기 신원 · 허용 목록)는 그대로 둔다.
///
/// # Errors
/// 권한이 없거나 OS의 해제 명령이 실패하면 그 까닭.
pub fn disable(os: OsKind) -> Result<(), String> {
    if !is_admin(os) {
        return Err(format!(
            "removing the system service needs an administrator ({})",
            admin_hint(os)
        ));
    }
    match os {
        OsKind::Xdg => disable_systemd(),
        OsKind::MacOs => disable_launchd(),
        OsKind::Windows => disable_task(),
    }
}

fn is_our_unit(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.starts_with(UNIT_OURS))
}

/// 묶음 쓰기를 받아들이는 묶음: root(0)와 Debian의 `staff`(50 — 옛 Debian의 `/usr/local`이 이 묶음에
/// 쓰기를 준다 · 관리자가 일부러 넣어야 드는 묶음이다). `users`(100) 같은 묶음은 일반 사용자가 저절로 든다.
#[cfg(any(unix, test))]
const ADMIN_GROUPS: [u32; 2] = [0, 50];

/// 그 주인 · 묶음 · 권한이면 관리자만 바꿀 수 있는가: root의 것이고, 그 밖이 쓸 수 없고, 묶음이 쓸 수
/// 있다면 관리자 묶음이어야 한다.
#[cfg(any(unix, test))]
fn admin_only(uid: u32, gid: u32, mode: u32) -> bool {
    uid == 0 && mode & 0o002 == 0 && (mode & 0o020 == 0 || ADMIN_GROUPS.contains(&gid))
}

/// 그 파일과 위의 모든 폴더가 관리자만 바꿀 수 있는가.
#[cfg(unix)]
fn only_root_can_replace(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    path.ancestors().all(|part| {
        std::fs::metadata(part).is_ok_and(|meta| admin_only(meta.uid(), meta.gid(), meta.mode()))
    })
}

#[cfg(not(unix))]
fn only_root_can_replace(_path: &Path) -> bool {
    true
}

/// `args`가 `--system` 말고 다른 것을 담고 있는가(패키지의 유닛은 인자를 받지 않는다).
fn has_options(args: &[String]) -> bool {
    args.iter().any(|arg| arg != "--system")
}

fn enable_systemd(exe: &str, args: &[String]) -> Result<Enabled, String> {
    if !Path::new("/run/systemd/system").is_dir() {
        return Err("this system does not run systemd".to_owned());
    }
    let unit = Path::new(UNIT);
    // /etc의 유닛이 패키지의 것보다 먼저다 — 우리가 쓴 것이 남아 있으면 그것을 고쳐 쓴다.
    let packaged = !unit.exists() && PACKAGED_UNITS.iter().any(|path| Path::new(path).is_file());
    if packaged {
        if has_options(args) {
            return Err(
                "the packaged service takes no options here; put them in its settings file \
                 (sudo nexa-link --system config --set <key>=<value>)"
                    .to_owned(),
            );
        }
    } else {
        if autostart::hidden_from_system_service(exe) {
            return Err(
                "this program is inside a home folder, which the service cannot see; copy it to \
                 /usr/local/bin and run it from there"
                    .to_owned(),
            );
        }
        if !only_root_can_replace(Path::new(exe)) {
            return Err(format!(
                "{exe} or a folder above it can be changed by someone other than root; the \
                 service would run whatever is put there. Put the program where only root can \
                 write (owner root, no write for others: /usr/local/bin on most systems) and run \
                 it from there"
            ));
        }
        if unit.exists() && !is_our_unit(unit) {
            return Err(format!("{UNIT} exists and was not written by nexa-link"));
        }
        let text = autostart::system_definition(OsKind::Xdg, exe, args);
        std::fs::write(unit, text).map_err(|e| format!("{UNIT}: {e}"))?;
    }
    run(systemctl(), &["daemon-reload"])?;
    run(systemctl(), &["enable", UNIT_NAME])?;
    // 이미 떠 있던 것도 새 정의로 다시 띄운다(`enable --now`는 도는 서비스를 그대로 둔다).
    run(systemctl(), &["restart", UNIT_NAME])?;
    Ok(Enabled {
        program: if packaged {
            "the packaged service".to_owned()
        } else {
            exe.to_owned()
        },
        notes: Vec::new(),
    })
}

fn disable_systemd() -> Result<(), String> {
    let unit = Path::new(UNIT);
    let known = unit.exists() || PACKAGED_UNITS.iter().any(|u| Path::new(u).is_file());
    if !known {
        return Ok(());
    }
    run(systemctl(), &["disable", "--now", UNIT_NAME])?;
    if is_our_unit(unit) {
        std::fs::remove_file(unit).map_err(|e| format!("{UNIT}: {e}"))?;
        run(systemctl(), &["daemon-reload"])?;
    }
    Ok(())
}

/// launchd에서 서비스를 내리고 사라질 때까지 기다린다(곧바로 다시 올리면 "이미 있다"로 실패할 수 있다).
fn bootout_and_wait() -> Result<(), String> {
    let target = format!("system/{}", autostart::SYSTEM_LABEL);
    let _ = run("/bin/launchctl", &["bootout", &target]);
    for _ in 0..SETTLE_TRIES {
        if run("/bin/launchctl", &["print", &target]).is_err() {
            return Ok(());
        }
        std::thread::sleep(SETTLE_WAIT);
    }
    Err("the running service did not stop in time".to_owned())
}

fn enable_launchd(exe: &str, args: &[String]) -> Result<Enabled, String> {
    // 1) 역할 계정(설치본과 같은 스크립트).
    run("/bin/sh", &["-c", MAC_ACCOUNT_SH, "account.sh", "create"])?;
    // 2) 프로그램을 root만 쓰는 자리에 둔다 — 서비스는 사용자가 바꿀 수 있는 자리의 것을 띄우지 않는다.
    let same = std::fs::canonicalize(MAC_PROGRAM).is_ok_and(|there| there == Path::new(exe));
    if !same {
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
    bootout_and_wait()?;
    let text = autostart::system_definition(OsKind::MacOs, MAC_PROGRAM, args);
    std::fs::write(MAC_PLIST, text).map_err(|e| format!("{MAC_PLIST}: {e}"))?;
    run("/usr/sbin/chown", &["root:wheel", MAC_PLIST])?;
    run("/bin/chmod", &["644", MAC_PLIST])?;
    run("/bin/launchctl", &["bootstrap", "system", MAC_PLIST])?;
    Ok(Enabled {
        program: MAC_PROGRAM.to_owned(),
        notes: Vec::new(),
    })
}

fn disable_launchd() -> Result<(), String> {
    if !Path::new(MAC_PLIST).exists() {
        return Ok(());
    }
    bootout_and_wait()?;
    std::fs::remove_file(MAC_PLIST).map_err(|e| format!("{MAC_PLIST}: {e}"))
}

/// Windows에서 서비스가 띄울 프로그램의 자리(`%ProgramFiles%\Nexa Link\nexa-link.exe`).
fn windows_program() -> Result<PathBuf, String> {
    let root = std::env::var_os("ProgramFiles")
        .filter(|v| !v.is_empty())
        .ok_or("the ProgramFiles folder is not known (environment variable)")?;
    Ok(PathBuf::from(root)
        .join(WINDOWS_PROGRAM_FOLDER)
        .join("nexa-link.exe"))
}

/// 돌고 있는 작업을 끝내고 끝난 것을 볼 때까지 기다린다(도는 중에는 `/Run`이 새로 띄우지 않는다).
///
/// 상태는 PowerShell의 열거형 이름으로 읽는다(`schtasks /Query`의 상태 글은 표시 언어를 따른다).
fn end_task_and_wait() -> Result<(), String> {
    let _ = run(&win("schtasks"), &["/End", "/TN", WINDOWS_TASK]);
    let ask = format!("(Get-ScheduledTask -TaskName '{WINDOWS_TASK}').State");
    for _ in 0..SETTLE_TRIES {
        let running = run(
            &win("powershell"),
            &["-NoProfile", "-NonInteractive", "-Command", &ask],
        )
        .is_ok_and(|out| out.trim() == "Running");
        if !running {
            return Ok(());
        }
        std::thread::sleep(SETTLE_WAIT);
    }
    Err("the running task did not stop in time".to_owned())
}

fn delete_rule() {
    let _ = run(
        &win("netsh"),
        &[
            "advfirewall",
            "firewall",
            "delete",
            "rule",
            &format!("name={WINDOWS_RULE}"),
        ],
    );
}

fn enable_task(exe: &str, args: &[String]) -> Result<Enabled, String> {
    let schtasks = win("schtasks");
    // 1) 이미 도는 것을 먼저 끝낸다(프로그램 파일을 바꿔야 하고, 새 정의로 다시 띄운다).
    end_task_and_wait()?;
    // 2) 프로그램을 관리자만 쓰는 자리에 둔다 — SYSTEM의 작업은 사용자가 바꿀 수 있는 자리의 것을 띄우지 않는다.
    let dest = windows_program()?;
    let same = std::fs::canonicalize(&dest).is_ok_and(|there| there == Path::new(exe));
    if !same {
        let folder = dest.parent().ok_or("no program folder")?;
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        // 막 끝난 프로그램의 파일이 잠깐 잠겨 있을 수 있다 — 몇 번 다시 해 본다.
        let mut copied = std::fs::copy(exe, &dest);
        for _ in 0..SETTLE_TRIES {
            if copied.is_ok() {
                break;
            }
            std::thread::sleep(SETTLE_WAIT);
            copied = std::fs::copy(exe, &dest);
        }
        if let Err(e) = copied {
            // 그 자리의 프로그램이 다른 일(connect 등)로 떠 있으면 바꾸지 못한다. 멈춰 둔 옛 작업은 다시 띄운다.
            let _ = run(&schtasks, &["/Run", "/TN", WINDOWS_TASK]);
            return Err(format!(
                "{}: {e} (is nexa-link running from that folder? close it and try again; nothing was changed)",
                dest.display()
            ));
        }
    }
    let program = dest.to_str().ok_or("the program path is not valid UTF-8")?;
    let command = autostart::windows_task_command(program, args).ok_or(
        "the program path or an option contains a character that cannot be written safely in a \
         scheduled task command",
    )?;
    // 3) 설정 폴더를 SYSTEM과 관리자만 열게 한다(남이 먼저 만들어 둔 폴더는 치워 두고 쓰지 않는다 —
    //    그때는 기기 신원이 새로 생기므로 스크립트가 한 말을 사용자에게 전한다).
    let said = run(
        &win("powershell"),
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            autostart::WINDOWS_SAFE_FOLDER,
        ],
    )?;
    let notes = said
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    // 4) 부팅 때 도는 작업 · 방화벽 규칙. 규칙을 못 만들면 작업도 되돌린다(반쯤 등록된 채 두지 않는다).
    run(
        &schtasks,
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
    delete_rule();
    let rule = run(
        &win("netsh"),
        &[
            "advfirewall",
            "firewall",
            "add",
            "rule",
            &format!("name={WINDOWS_RULE}"),
            "dir=in",
            "action=allow",
            "protocol=UDP",
            &format!("program={program}"),
        ],
    );
    if let Err(why) = rule {
        let _ = run(&schtasks, &["/Delete", "/TN", WINDOWS_TASK, "/F"]);
        return Err(why);
    }
    run(&schtasks, &["/Run", "/TN", WINDOWS_TASK])?;
    Ok(Enabled {
        program: program.to_owned(),
        notes,
    })
}

fn disable_task() -> Result<(), String> {
    let schtasks = win("schtasks");
    // 관리자로 돌고 있다(위에서 봤다) — 여기서 못 찾으면 정말 없는 것이다.
    if run(&schtasks, &["/Query", "/TN", WINDOWS_TASK]).is_err() {
        return Ok(());
    }
    end_task_and_wait()?;
    run(&schtasks, &["/Delete", "/TN", WINDOWS_TASK, "/F"])?;
    delete_rule();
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
        // 이 사용자의 임시 폴더 안의 파일은 root만 바꿀 수 있는 자리가 아니다.
        #[cfg(unix)]
        assert!(!only_root_can_replace(&ours));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_account_script_is_the_installer_one_and_takes_create() {
        assert!(MAC_ACCOUNT_SH.contains("NAME=_nexalink"));
        assert!(MAC_ACCOUNT_SH.contains("create)"));
        // `sh -c <스크립트> <이름> create`로 돌린다 — 스크립트가 제 자리($0)의 다른 파일에 기대면 안 된다.
        assert!(!MAC_ACCOUNT_SH.contains("dirname"));
    }

    #[test]
    fn os_tools_are_absolute_and_long_arguments_are_cut_in_errors() {
        for tool in ["schtasks", "netsh", "whoami", "powershell"] {
            let path = win(tool);
            assert!(
                path.contains("\\System32\\") && path.ends_with(".exe"),
                "{path}"
            );
        }
        assert!(systemctl().starts_with('/'));
        assert_eq!(brief("--system"), "--system");
        let cut = brief(MAC_ACCOUNT_SH);
        assert!(cut.ends_with('…') && cut.chars().count() <= 41, "{cut}");
    }

    #[test]
    fn only_root_owned_places_without_write_for_ordinary_users_pass() {
        // (주인, 묶음, 권한) → 관리자만 바꿀 수 있는가.
        assert!(admin_only(0, 0, 0o755));
        assert!(admin_only(0, 0, 0o775));
        assert!(admin_only(0, 50, 0o2775)); // 옛 Debian의 /usr/local(staff)
        assert!(admin_only(0, 100, 0o755)); // 묶음이 쓰지 못하면 어느 묶음이든
        assert!(!admin_only(0, 100, 0o775)); // users는 일반 사용자가 저절로 든다
        assert!(!admin_only(0, 999, 0o775));
        assert!(!admin_only(0, 0, 0o777)); // 누구나 쓴다(CI 러너의 /usr/local/bin)
        assert!(!admin_only(1000, 0, 0o755)); // root의 것이 아니다
    }

    #[test]
    fn only_the_system_word_is_not_an_option() {
        assert!(!has_options(&["--system".to_owned()]));
        assert!(has_options(&["--system".to_owned(), "--bind".to_owned()]));
    }
}
