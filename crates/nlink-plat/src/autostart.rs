//! 자동 시작 정의 — 로그인할 때 `expose`를 띄우는 OS별 정의를 글로 만든다(순수 함수).
//!
//! 이 프로그램은 정의를 **출력만** 한다. 파일을 두거나 등록하는 것은 사용자가 한다(사용자 계정의 자동
//! 시작 목록은 프로젝트 밖 자원이다). 로그인한 사용자 권한으로 도는 정의다 — 로그인 전부터 도는
//! 시스템 서비스(RDP 대상 PC에 필요)는 별도 단계(docs/MILESTONES M5)다.

use crate::home::OsKind;

/// 정의의 이름(launchd 라벨 · 파일 이름의 뿌리).
pub const LABEL: &str = "com.sosomlab.nexa-link";

/// `exe expose <args...>`를 로그인 때 띄우는 정의와, 등록 방법 안내(주석 줄).
pub fn definition(os: OsKind, exe: &str, args: &[String]) -> String {
    match os {
        OsKind::MacOs => launchd(exe, args),
        OsKind::Xdg => systemd(exe, args),
        OsKind::Windows => schtasks(exe, args),
    }
}

/// `exe expose --system <args...>`를 **부팅할 때**(로그인 전부터) 띄우는 시스템 서비스 정의와 등록 안내.
/// `args`에는 `--system`이 이미 들어 있어야 한다(홈 = 기기 공용 폴더).
pub fn system_definition(os: OsKind, exe: &str, args: &[String]) -> String {
    match os {
        OsKind::MacOs => launch_daemon(exe, args),
        OsKind::Xdg => systemd_system(exe, args),
        OsKind::Windows => schtasks_system(exe, args),
    }
}

/// 시스템 서비스의 launchd 라벨(사용자 정의와 겹치지 않게 따로 둔다).
pub const SYSTEM_LABEL: &str = "com.sosomlab.nexa-link.system";

/// macOS 시스템 서비스가 쓰는 역할 계정(DR-22). root로 돌리지 않는다 — 데몬에 틈이 있어도 그 계정이
/// 가진 것(자기 홈의 신원 키 · 허용 목록)까지만 닿는다. 계정은 설치본이 만든다
/// (`packaging/macos/scripts/account.sh`).
pub const MACOS_SERVICE_USER: &str = "_nexalink";

fn launch_daemon(exe: &str, args: &[String]) -> String {
    let mut items = format!(
        "        <string>{}</string>\n        <string>expose</string>\n",
        xml(exe)
    );
    for arg in args {
        items.push_str(&format!("        <string>{}</string>\n", xml(arg)));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<!--\n  System service (LaunchDaemon): starts at boot, before anyone logs in. Needs an administrator.\n\
  The installer package does all of this; by hand:\n\
  Account:  the service runs as the role account {MACOS_SERVICE_USER} (not root). Create it once and give it\n\
            the settings folder (owner {MACOS_SERVICE_USER}, mode 700); the script account.sh in the source\n\
            tree under packaging/macos/scripts does the first part when run with sudo and the word create.\n\
  Save as:  /Library/LaunchDaemons/{SYSTEM_LABEL}.plist   (owner root:wheel, mode 644)\n\
  Start:    sudo launchctl bootstrap system /Library/LaunchDaemons/{SYSTEM_LABEL}.plist\n\
  Stop:     sudo launchctl bootout system/{SYSTEM_LABEL}\n\
  Manage:   run nexa-link with sudo and the option named system (written with two leading dashes),\n\
            for example with allow, allowed, revoke, status, stop, id\n\
  Settings: /Library/Application Support/nexa-link   (device-wide; not your user folder)\n\
  Restarts if it fails, not after 'nexa-link stop'.\n\
  The program must stay at the path below; put it where only root can replace it. Not /usr/local/bin:\n\
  on a Mac with Homebrew an ordinary user owns that folder and could swap the program.\n\
  If the macOS application firewall is on, allow the program for incoming connections in System Settings.\n-->\n\
<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>{SYSTEM_LABEL}</string>\n    <key>UserName</key>\n    <string>{MACOS_SERVICE_USER}</string>\n    <key>GroupName</key>\n    <string>{MACOS_SERVICE_USER}</string>\n    <key>ProgramArguments</key>\n    <array>\n{items}    </array>\n    <key>RunAtLoad</key>\n    <true/>\n    <key>KeepAlive</key>\n    <dict>\n        <key>SuccessfulExit</key>\n        <false/>\n    </dict>\n    <key>ProcessType</key>\n    <string>Background</string>\n</dict>\n</plist>\n"
    )
}

/// systemd가 서비스에서 가리는 자리(`ProtectHome=yes`) 아래의 프로그램인가 — 그러면 서비스가 뜨지 못한다.
pub(crate) fn hidden_from_system_service(exe: &str) -> bool {
    ["/home/", "/root/", "/run/user/"]
        .iter()
        .any(|p| exe.starts_with(p))
}

fn systemd_system(exe: &str, args: &[String]) -> String {
    let mut command = format!("{} expose", systemd_word(exe));
    for arg in args {
        command.push(' ');
        command.push_str(&systemd_word(arg));
    }
    let warning = if hidden_from_system_service(exe) {
        "# WARNING: this program is inside a home folder, which the service cannot see (ProtectHome=yes).\n\
#          Copy it to /usr/local/bin first and run 'autostart --system' from there.\n"
    } else {
        ""
    };
    format!(
        "# System service: starts at boot, before anyone logs in. Needs root.\n\
# Save as:  /etc/systemd/system/nexa-link.service\n\
# Start:    sudo systemctl daemon-reload && sudo systemctl enable --now nexa-link\n\
# Stop:     sudo systemctl disable --now nexa-link\n\
# Manage:   sudo nexa-link --system allow ...   (also: allowed, revoke, status, stop, id)\n\
# Settings: /var/lib/nexa-link   (device-wide; not your user folder)\n\
# Runs as an unprivileged account that systemd makes for it (DynamicUser), with the file system read-only\n\
# except its own settings folder. Restarts if it fails, not after 'nexa-link stop'.\n\
{warning}\
[Unit]\nDescription=Nexa Link (expose, system service)\nAfter=network-online.target\nWants=network-online.target\n\n\
[Service]\nExecStart={command}\nRestart=on-failure\nRestartSec=5\n\
DynamicUser=yes\nStateDirectory=nexa-link\nStateDirectoryMode=0700\n\
NoNewPrivileges=yes\nCapabilityBoundingSet=\nProtectSystem=strict\nProtectHome=yes\nPrivateTmp=yes\nPrivateDevices=yes\n\
ProtectKernelTunables=yes\nProtectKernelModules=yes\nProtectControlGroups=yes\n\
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK\nRestrictNamespaces=yes\nLockPersonality=yes\n\
MemoryDenyWriteExecute=yes\nSystemCallArchitectures=native\n\n\
[Install]\nWantedBy=multi-user.target\n"
    )
}

/// 기기 공용 설정 폴더를 안전하게 만드는 PowerShell 한 줄(명령 프롬프트의 큰따옴표 안에 들어가므로
/// 큰따옴표와 `%`를 쓰지 않는다).
///
/// `%ProgramData%` 아래에는 일반 사용자도 폴더를 만들 수 있다 — 설치 전에 누가 같은 이름의 폴더(또는
/// 다른 곳을 가리키는 연결 폴더)를 만들어 두면 그 사람이 소유자로 남아 신원 키 · 허용 목록을 읽고 고칠 수
/// 있다. 그래서 ① 이미 있는 폴더는 **관리자/SYSTEM이 소유하고 · 물려받은 권한이 없고 · 두 계정 말고는
/// 권한이 없고 · 연결 폴더가 아닐 때만** 믿고, 아니면 옆으로 치운다(내용을 쓰지 않는다) ② 새 폴더는
/// 권한을 붙여서 한 번에 만든다(만든 뒤 좁히면 그 사이에 파일을 심을 수 있다) ③ 끝에 다시 확인해서
/// 아니면 실패로 끝낸다 — 실패하면 작업을 등록하지 않는다.
pub(crate) const WINDOWS_SAFE_FOLDER: &str = "$ErrorActionPreference='Stop'; \
$d=Join-Path $env:ProgramData 'nexa-link'; $t='S-1-5-18','S-1-5-32-544'; \
$n=[Security.Principal.SecurityIdentifier]; \
function Safe { $i=Get-Item -LiteralPath $d -Force; if($i.Attributes -band 1024){return $false}; \
$a=$i.GetAccessControl(); if(-not $a.AreAccessRulesProtected){return $false}; \
if($t -notcontains $a.GetOwner($n).Value){return $false}; \
foreach($r in $a.GetAccessRules($true,$false,$n)){if($t -notcontains $r.IdentityReference.Value){return $false}}; \
return $true }; \
if(Get-Item -LiteralPath $d -Force -ErrorAction SilentlyContinue){ if(-not (Safe)){ \
$o='nexa-link.untrusted-'+(Get-Date -Format yyyyMMddHHmmss); Rename-Item -LiteralPath $d -NewName $o; \
Write-Host ('The existing settings folder was not safe (made by someone other than an administrator, or open to other users). It was set aside as '+$o+' and a new one was made.') } }; \
if(-not (Get-Item -LiteralPath $d -Force -ErrorAction SilentlyContinue)){ \
$s=New-Object Security.AccessControl.DirectorySecurity; \
$s.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'); \
[void][IO.Directory]::CreateDirectory($d,$s) }; \
if(-not (Safe)){ throw 'the settings folder is not safe' }";

/// 부팅 때 도는 작업의 명령 한 줄(`"프로그램" expose "인자"…`) — 프로그램이 직접 등록할 때 쓴다
/// (`service::enable`). 안전하게 적을 수 없는 글자가 있으면 `None`.
pub(crate) fn windows_task_command(exe: &str, args: &[String]) -> Option<String> {
    let mut words = vec![windows_word(exe), Some("expose".to_owned())];
    words.extend(args.iter().map(|a| windows_word(a)));
    Some(words.into_iter().collect::<Option<Vec<_>>>()?.join(" "))
}

fn schtasks_system(exe: &str, args: &[String]) -> String {
    let mut words = vec![windows_word(exe), Some("expose".to_owned())];
    words.extend(args.iter().map(|a| windows_word(a)));
    let (Some(words), Some(program)) = (
        words.into_iter().collect::<Option<Vec<_>>>(),
        windows_word(exe),
    ) else {
        return "REM A path or option contains a character that cannot be written safely in a scheduled task command (one of \" & | < > ^ %), or ends with a backslash. Use a path without them.\r\n".to_owned();
    };
    let command = words.join(" ").replace('"', "\\\"");
    format!(
        "REM System service (boot-time task): starts when Windows starts, before anyone logs on.\r\n\
REM Run these in an elevated Command Prompt (cmd.exe as administrator, not PowerShell):\r\n\
REM 1) the device-wide settings folder, for SYSTEM and Administrators only (it holds the device key).\r\n\
REM    Any user can create folders under ProgramData, so a folder that is already there is used only\r\n\
REM    if an administrator made it and nobody else can open it; otherwise it is set aside, not used:\r\n\
set \"NLINK_FOLDER_OK=\"\r\n\
powershell -NoProfile -NonInteractive -Command \"{WINDOWS_SAFE_FOLDER}\" && set \"NLINK_FOLDER_OK=1\"\r\n\
if not defined NLINK_FOLDER_OK echo The settings folder could not be made safe; nothing was registered.\r\n\
REM 2) the boot-time task and the firewall rule (skipped if step 1 failed):\r\n\
if defined NLINK_FOLDER_OK schtasks /Create /TN \"Nexa Link (system)\" /SC ONSTART /RU SYSTEM /RL HIGHEST /F /TR \"{command}\"\r\n\
if defined NLINK_FOLDER_OK netsh advfirewall firewall add rule name=\"Nexa Link\" dir=in action=allow protocol=UDP program={program}\r\n\
REM Start now:  schtasks /Run /TN \"Nexa Link (system)\"\r\n\
REM Remove:     schtasks /Delete /TN \"Nexa Link (system)\" /F\r\n\
REM             netsh advfirewall firewall delete rule name=\"Nexa Link\"\r\n\
REM Manage (elevated):  nexa-link --system allow ...   (also: allowed, revoke, id, status, stop)\r\n\
REM Settings: %ProgramData%\\nexa-link   (device-wide; not your user folder)\r\n\
REM Note: runs as SYSTEM (a low-privilege account is not set up yet).\r\n\
REM Note: this is a Task Scheduler task, not a Windows service; it is not restarted if it fails.\r\n\
REM       Not verified on a real PC yet: check the task's Conditions and Settings tabs (battery, 3-day stop).\r\n\
REM The program must stay at this path; keep it where only administrators can replace it.\r\n"
    )
}

/// XML 글자 자리에 들어갈 문자열로 바꾼다.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

fn launchd(exe: &str, args: &[String]) -> String {
    let mut items = format!(
        "        <string>{}</string>\n        <string>expose</string>\n",
        xml(exe)
    );
    for arg in args {
        items.push_str(&format!("        <string>{}</string>\n", xml(arg)));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<!--\n  Save as:  ~/Library/LaunchAgents/{LABEL}.plist\n  Start:    launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/{LABEL}.plist\n  Stop:     launchctl bootout gui/$(id -u)/{LABEL}\n  Runs 'expose' when you log in and restarts it if it fails (not after 'nexa-link stop').\n-->\n\
<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>{LABEL}</string>\n    <key>ProgramArguments</key>\n    <array>\n{items}    </array>\n    <key>RunAtLoad</key>\n    <true/>\n    <key>KeepAlive</key>\n    <dict>\n        <key>SuccessfulExit</key>\n        <false/>\n    </dict>\n    <key>ProcessType</key>\n    <string>Background</string>\n</dict>\n</plist>\n"
    )
}

/// systemd 단위 파일의 `ExecStart` 한 칸 — 큰따옴표로 감싸고 `\` · `"` · `%` · `$`를 풀어 쓴다.
fn systemd_word(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn systemd(exe: &str, args: &[String]) -> String {
    let mut command = format!("{} expose", systemd_word(exe));
    for arg in args {
        command.push(' ');
        command.push_str(&systemd_word(arg));
    }
    format!(
        "# Save as:  ~/.config/systemd/user/nexa-link.service\n\
# Start:    systemctl --user daemon-reload && systemctl --user enable --now nexa-link\n\
# Stop:     systemctl --user disable --now nexa-link\n\
# Runs 'expose' while you are logged in and restarts it if it fails (not after 'nexa-link stop').\n\
[Unit]\nDescription=Nexa Link (expose)\nAfter=network-online.target\n\n\
[Service]\nExecStart={command}\nRestart=on-failure\nRestartSec=5\n\n\
[Install]\nWantedBy=default.target\n"
    )
}

/// Windows 명령 줄의 한 칸 — 큰따옴표로 감싼다. 다음 값은 안전하게 적을 길이 없어 쓰지 않는다:
/// - 큰따옴표 · 명령 프롬프트가 뜻을 두는 글자(`& | < > ^ %`): `/TR` 값 안의 `\"`를 명령 프롬프트는
///   따옴표의 끝으로 읽으므로 그 뒤 글자가 따옴표 밖에 놓인다 — `&`가 있으면 거기서 명령이 잘린다.
/// - `\`로 끝나는 값: 닫는 따옴표 앞의 `\`가 따옴표를 글자로 바꿔 인자가 뒤와 붙는다.
fn windows_word(text: &str) -> Option<String> {
    let unsafe_char =
        |c: char| matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '%') || c.is_control();
    (!text.contains(unsafe_char) && !text.ends_with('\\')).then(|| format!("\"{text}\""))
}

fn schtasks(exe: &str, args: &[String]) -> String {
    let mut words = vec![windows_word(exe), Some("expose".to_owned())];
    words.extend(args.iter().map(|a| windows_word(a)));
    let Some(words) = words.into_iter().collect::<Option<Vec<_>>>() else {
        return "REM A path or option contains a character that cannot be written safely in a scheduled task command (one of \" & | < > ^ %), or ends with a backslash. Use a path without them.\r\n".to_owned();
    };
    // schtasks의 /TR 값은 큰따옴표로 감싸고, 그 안의 큰따옴표는 \" 로 쓴다.
    let command = words.join(" ").replace('"', "\\\"");
    format!(
        "REM Run this once in Command Prompt (cmd.exe, not PowerShell) to start 'expose' whenever you log on:\r\n\
schtasks /Create /TN \"Nexa Link\" /SC ONLOGON /RL LIMITED /F /TR \"{command}\"\r\n\
REM Remove:  schtasks /Delete /TN \"Nexa Link\" /F\r\n\
REM Note: with --background in the command the agent leaves the console (a console window may flash at logon);\r\n\
REM       without it the task runs in a console window that stays open.\r\n\
REM Note: Task Scheduler defaults may keep the task from starting on battery power and may stop it after 3 days;\r\n\
REM       check the Conditions and Settings tabs of the task (not verified on a real PC yet).\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn system_unit_runs_unprivileged_and_sandboxed_from_the_device_wide_folder() {
        let text = system_definition(
            OsKind::Xdg,
            "/usr/local/bin/nexa-link",
            &sys(&["--system", "--relay", "https://relay.example"]),
        );
        assert!(text.contains(
            "ExecStart=\"/usr/local/bin/nexa-link\" expose \"--system\" \"--relay\" \"https://relay.example\"\n"
        ));
        for line in [
            "DynamicUser=yes",
            "StateDirectory=nexa-link",
            "StateDirectoryMode=0700",
            "NoNewPrivileges=yes",
            "CapabilityBoundingSet=\n",
            "ProtectSystem=strict",
            "Restart=on-failure",
            "WantedBy=multi-user.target",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
        assert!(!text.contains("WARNING"));
        // 홈 폴더 안의 프로그램은 서비스가 보지 못한다 — 경고를 낸다.
        for exe in ["/home/u/bin/nexa-link", "/root/nexa-link"] {
            assert!(system_definition(OsKind::Xdg, exe, &sys(&["--system"])).contains("WARNING"));
        }
    }

    #[test]
    fn launch_daemon_uses_its_own_label_and_escapes_xml() {
        let text = system_definition(
            OsKind::MacOs,
            "/usr/local/bin/nexa <link>",
            &sys(&["--system"]),
        );
        assert!(text.contains(&format!("<string>{SYSTEM_LABEL}</string>")));
        assert_ne!(SYSTEM_LABEL, LABEL);
        assert!(text.contains("<string>/usr/local/bin/nexa &lt;link&gt;</string>"));
        // root가 아니라 전용 역할 계정으로 돈다(DR-22).
        assert!(text.contains("<key>UserName</key>\n    <string>_nexalink</string>"));
        assert!(text.contains("<key>GroupName</key>\n    <string>_nexalink</string>"));
        assert!(!text.contains("Runs as root"));
        assert!(text.contains("<string>--system</string>"));
        assert!(text.contains("/Library/LaunchDaemons/"));
        assert!(text.contains("<key>SuccessfulExit</key>\n        <false/>"));
        // 주석 안에는 `--`가 연달아 나올 수 없다(XML 규칙) — 안내 줄의 옵션 표기에 주의.
        let comment = &text[text.find("<!--").expect("open") + 4..text.find("-->").expect("close")];
        assert!(!comment.contains("--"), "{comment}");
    }

    #[test]
    fn windows_system_task_starts_at_boot_as_system_and_refuses_unsafe_paths() {
        let text = system_definition(
            OsKind::Windows,
            "C:\\Program Files\\Nexa Link\\nexa-link.exe",
            &sys(&["--system"]),
        );
        assert!(text.contains("/SC ONSTART /RU SYSTEM"));
        // 신원 키가 든 폴더를 안전하게 만드는 줄이 작업 등록보다 앞에 있고, 등록은 그 성공에 걸려 있다.
        let (folder, task) = (
            text.find("\" && set \"NLINK_FOLDER_OK=1\"\r\n"),
            text.find("\r\nif defined NLINK_FOLDER_OK schtasks /Create"),
        );
        assert!(folder.is_some() && folder < task, "{text}");
        assert!(text.contains("set \"NLINK_FOLDER_OK=\"\r\npowershell -NoProfile"));
        // 폴더는 권한을 붙여 한 번에 만든다(SYSTEM · 관리자만 · 물려받지 않음 · 소유자 = 관리자 그룹).
        assert!(text.contains("'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'"));
        // 명령 프롬프트의 큰따옴표 안에 들어가는 글이라 큰따옴표 · % · 줄바꿈이 없어야 한다.
        assert!(!WINDOWS_SAFE_FOLDER.contains(['"', '%', '\r', '\n', '^', '!']));
        assert!(!text.contains("not available on Windows"));
        assert!(text.contains(
            "/TR \"\\\"C:\\Program Files\\Nexa Link\\nexa-link.exe\\\" expose \\\"--system\\\"\"\r\n"
        ));
        assert!(text.contains("program=\"C:\\Program Files\\Nexa Link\\nexa-link.exe\"\r\n"));
        let bad = system_definition(
            OsKind::Windows,
            "C:\\a&b\\nexa-link.exe",
            &sys(&["--system"]),
        );
        assert!(bad.starts_with("REM ") && !bad.contains("schtasks"));
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn launchd_definition_lists_each_argument_and_escapes_xml() {
        let text = definition(
            OsKind::MacOs,
            "/Applications/Nexa & Co/nexa-link",
            &args(&["--home", "/Users/x/<home>"]),
        );
        assert!(text.contains("<string>/Applications/Nexa &amp; Co/nexa-link</string>"));
        assert!(text.contains("<string>expose</string>"));
        assert!(text.contains("<string>--home</string>"));
        assert!(text.contains("<string>/Users/x/&lt;home&gt;</string>"));
        assert!(text.contains(&format!("<string>{LABEL}</string>")));
        assert!(text.contains("<key>KeepAlive</key>"));
        // 정상 종료(`stop`)는 다시 띄우지 않는다.
        assert!(text.contains("<key>SuccessfulExit</key>\n        <false/>"));
        // 주석 밖에는 날것의 '&'가 없어야 한다(주석 안의 안내 줄에도 쓰지 않는다).
        assert!(!text
            .replace("&amp;", "")
            .replace("&lt;", "")
            .replace("&gt;", "")
            .contains('&'));
    }

    #[test]
    fn systemd_definition_quotes_words_and_escapes_specifiers() {
        let text = definition(
            OsKind::Xdg,
            "/opt/nexa link/nexa-link",
            &args(&["--home", "/home/x/100%/$HOME \"q\""]),
        );
        assert!(
            text.contains(
                "ExecStart=\"/opt/nexa link/nexa-link\" expose \"--home\" \"/home/x/100%%/$$HOME \\\"q\\\"\"\n"
            ),
            "{text}"
        );
        assert!(text.contains("Restart=on-failure"));
        assert!(text.contains("WantedBy=default.target"));
    }

    #[test]
    fn windows_definition_is_one_schtasks_line_and_refuses_quotes() {
        let text = definition(
            OsKind::Windows,
            r"C:\Program Files\Nexa Link\nexa-link.exe",
            &args(&["--relay", "https://relay.example"]),
        );
        assert!(
            text.contains(
                r#"/TR "\"C:\Program Files\Nexa Link\nexa-link.exe\" expose \"--relay\" \"https://relay.example\"""#
            ),
            "{text}"
        );
        assert!(text.contains("/SC ONLOGON"));
        assert!(text.contains("/RL LIMITED"));
        // 안전하게 적을 수 없는 값이면 명령을 내지 않는다(틀린 명령을 조용히 내지 않는다).
        for exe in [
            r#"C:\a"b\nexa-link.exe"#,
            r"C:\Users\R&D\nexa-link.exe",
            r"C:\a|b\nexa-link.exe",
            r"C:\100%\nexa-link.exe",
            r"C:\a^b\nexa-link.exe",
        ] {
            let bad = definition(OsKind::Windows, exe, &[]);
            assert!(!bad.contains("schtasks /Create"), "{bad}");
        }
        let bad = definition(
            OsKind::Windows,
            r"C:\nexa-link.exe",
            &args(&["--home", r"C:\nl\"]),
        );
        assert!(!bad.contains("schtasks /Create"), "{bad}");
    }

    #[test]
    fn no_arguments_still_runs_expose() {
        for os in [OsKind::MacOs, OsKind::Xdg, OsKind::Windows] {
            assert!(definition(os, "/usr/bin/nexa-link", &[]).contains("expose"));
        }
    }
}
