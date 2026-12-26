//! 로그인할 때 띄우기 — 사용자 수준의 자동 시작을 **등록 · 해제**한다(DR-30 · 사용자 확정 2026-12-27).
//!
//! `autostart`는 정의를 글로 내기만 한다(등록은 사용자가). 여기는 사용자가 스위치(창의 설정 화면 ·
//! `nexa-link autostart --enable`)로 시킨 때에만 그 사용자의 자동 시작 자리에 실제로 두고 치운다.
//! 관리자 권한이 필요 없는 자리만 쓴다:
//!
//! | OS | 에이전트(`expose`) | 창 |
//! | --- | --- | --- |
//! | macOS | `~/Library/LaunchAgents/<라벨>.plist` | 같은 폴더 · 다른 라벨 |
//! | Linux | `~/.config/systemd/user/nexa-link.service` + `default.target.wants`의 연결 | `~/.config/autostart/nexa-link-ui.desktop` |
//! | Windows | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 값 | 같은 키 · 다른 이름 |
//!
//! 둔 것은 **다음 로그인부터** 듣는다(지금 띄우거나 내리지 않는다 — 그것은 Start · Stop이 한다).
//! 로그인 전부터 도는 시스템 서비스(`autostart --system` · 설치본)와는 다른 것이다.
//! 개발 산출물(`target/debug` · `target/release` 아래의 프로그램)은 등록하지 않는다 — 지워질 경로가
//! 로그인 항목에 남는다(형제 nexa-clip `nclip-plat::autostart`에서 겪은 일).
//! Windows의 레지스트리는 OS에 딸린 `reg.exe`로 읽고 쓴다(`unsafe` 없이 · 콘솔 창 없이).

use std::io;
use std::path::{Path, PathBuf};

use crate::autostart;
use crate::home::OsKind;

/// 로그인할 때 띄울 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// 에이전트(`nexa-link expose`).
    Agent,
    /// 창(`nexa-link-ui`).
    Window,
}

/// 창의 launchd 라벨 · 파일 이름의 뿌리(에이전트는 `autostart::LABEL`).
pub const WINDOW_LABEL: &str = "com.sosomlab.nexa-link.ui";

/// Windows `Run` 키의 값 이름.
const fn run_name(item: Item) -> &'static str {
    match item {
        Item::Agent => "Nexa Link",
        Item::Window => "Nexa Link Window",
    }
}

/// 파일로 두는 등록물(macOS · Linux).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// 둘 자리.
    pub path: PathBuf,
    /// 내용.
    pub text: String,
    /// 함께 둘 연결(Linux의 에이전트 — `systemctl --user enable`이 만드는 것과 같다).
    pub link: Option<PathBuf>,
}

/// 등록물의 자리와 내용(순수). Windows는 파일이 아니라 레지스트리 값이므로 `None`([`run_value`]).
///
/// `args` = 에이전트면 `expose` 뒤에 붙일 것, 창이면 프로그램 뒤에 붙일 것.
pub fn entry(
    os: OsKind,
    item: Item,
    user_home: &Path,
    exe: &str,
    args: &[String],
) -> Option<Entry> {
    match (os, item) {
        (OsKind::Windows, _) => None,
        (OsKind::MacOs, Item::Agent) => Some(Entry {
            path: launch_agents(user_home).join(format!("{}.plist", autostart::LABEL)),
            text: autostart::definition(os, exe, args),
            link: None,
        }),
        (OsKind::MacOs, Item::Window) => Some(Entry {
            path: launch_agents(user_home).join(format!("{WINDOW_LABEL}.plist")),
            text: window_plist(exe, args),
            link: None,
        }),
        (OsKind::Xdg, Item::Agent) => {
            let units = user_home.join(".config/systemd/user");
            Some(Entry {
                path: units.join("nexa-link.service"),
                text: autostart::definition(os, exe, args),
                link: Some(units.join("default.target.wants/nexa-link.service")),
            })
        }
        (OsKind::Xdg, Item::Window) => Some(Entry {
            path: user_home.join(".config/autostart/nexa-link-ui.desktop"),
            text: window_desktop(exe, args),
            link: None,
        }),
    }
}

fn launch_agents(user_home: &Path) -> PathBuf {
    user_home.join("Library/LaunchAgents")
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// 창은 로그인할 때 한 번 띄운다(닫으면 다시 띄우지 않는다 — `KeepAlive`를 두지 않는다).
fn window_plist(exe: &str, args: &[String]) -> String {
    let mut items = format!("        <string>{}</string>\n", xml(exe));
    for arg in args {
        items.push_str(&format!("        <string>{}</string>\n", xml(arg)));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<!-- Opens the Nexa Link window when you log in. Written by the window's Settings screen; turn it off there. -->\n\
<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>{WINDOW_LABEL}</string>\n    \
<key>ProgramArguments</key>\n    <array>\n{items}    </array>\n    <key>RunAtLoad</key>\n    <true/>\n    \
<key>ProcessType</key>\n    <string>Interactive</string>\n</dict>\n</plist>\n"
    )
}

/// `.desktop`의 `Exec` 한 칸 — 큰따옴표로 감싸고 그 안에서 뜻이 있는 글자를 풀어 쓴다(`%`는 `%%`).
fn desktop_word(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn window_desktop(exe: &str, args: &[String]) -> String {
    let mut command = desktop_word(exe);
    for arg in args {
        command.push(' ');
        command.push_str(&desktop_word(arg));
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=Nexa Link\n\
Comment=Opens the Nexa Link window when you log in\nExec={command}\nTerminal=false\n\
X-GNOME-Autostart-enabled=true\n"
    )
}

/// Windows `Run` 값: `"프로그램" "인자"…`. 안전하게 적을 수 없는 글자가 있으면 `None`
/// (큰따옴표 · 제어 문자 · `\`로 끝나는 값 — 닫는 따옴표를 글자로 바꾼다).
pub fn run_value(exe: &str, args: &[String]) -> Option<String> {
    let word = |text: &str| {
        let bad = text.contains(|c: char| c == '"' || c.is_control()) || text.ends_with('\\');
        (!bad && !text.is_empty()).then(|| format!("\"{text}\""))
    };
    let mut words = vec![word(exe)?];
    for arg in args {
        words.push(word(arg)?);
    }
    Some(words.join(" "))
}

/// cargo 산출물 폴더(`target/debug` · `target/release`) 아래의 프로그램인가.
pub fn is_dev_build(exe: &Path) -> bool {
    let parts: Vec<&str> = exe
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    parts
        .windows(2)
        .any(|w| w[0] == "target" && matches!(w[1], "debug" | "release"))
}

/// 등록물을 둔다(있으면 덮어쓴다 — 프로그램이 옮겨졌으면 새 경로로).
pub fn write_entry(entry: &Entry) -> io::Result<()> {
    let folder = entry.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    // 옆에 쓰고 바꿔 넣는다(쓰다 만 파일이 로그인 항목으로 남지 않게).
    let partial = entry.path.with_extension("partial");
    std::fs::write(&partial, &entry.text)?;
    std::fs::rename(&partial, &entry.path)?;
    if let Some(link) = &entry.link {
        if let Some(folder) = link.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let _ = std::fs::remove_file(link);
        link_to(&entry.path, link)?;
    }
    Ok(())
}

#[cfg(unix)]
fn link_to(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn link_to(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// 등록물을 치운다(없어도 된다).
pub fn remove_entry(entry: &Entry) -> io::Result<()> {
    for path in entry.link.iter().chain([&entry.path]) {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// 등록물이 있는가(연결이 딸린 것은 연결까지 있어야 듣는다).
pub fn entry_exists(entry: &Entry) -> bool {
    entry.path.is_file()
        && entry
            .link
            .as_ref()
            .is_none_or(|l| l.symlink_metadata().is_ok())
}

fn user_home() -> io::Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))
}

fn text(path: &Path) -> io::Result<&str> {
    path.to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the program path is not UTF-8"))
}

fn dev_build() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "this program is a development build (under target/); it is not registered to start at login",
    )
}

/// 로그인할 때 `exe`를 띄우게 등록한다. `args`의 뜻은 [`entry`]와 같다(에이전트면 `expose` 뒤).
pub fn register(item: Item, exe: &Path, args: &[String]) -> io::Result<()> {
    if is_dev_build(exe) {
        return Err(dev_build());
    }
    let exe = text(exe)?;
    if crate::platform::OS_KIND == OsKind::Windows {
        let mut all = Vec::new();
        if item == Item::Agent {
            all.push("expose".to_owned());
        }
        all.extend(args.iter().cloned());
        return register_run(item, exe, &all);
    }
    let entry = entry(crate::platform::OS_KIND, item, &user_home()?, exe, args)
        .ok_or(io::ErrorKind::Unsupported)?;
    write_entry(&entry)
}

/// Windows: `launcher`가 대신 띄우게 등록한다 — 콘솔 프로그램인 에이전트를 `Run`에 바로 적으면 로그인할
/// 때마다 까만 창이 뜬다. 창 프로그램(콘솔이 없다)이 `--start-agent`로 조용히 띄운다.
pub fn register_command(item: Item, program: &Path, args: &[String]) -> io::Result<()> {
    if is_dev_build(program) {
        return Err(dev_build());
    }
    register_run(item, text(program)?, args)
}

fn register_run(item: Item, exe: &str, args: &[String]) -> io::Result<()> {
    let value = run_value(exe, args).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the program path or an option has a character that cannot be written to the Run key",
        )
    })?;
    reg(&[
        "add",
        RUN_KEY,
        "/v",
        run_name(item),
        "/t",
        "REG_SZ",
        "/d",
        &value,
        "/f",
    ])
}

/// 등록을 지운다(없어도 된다).
pub fn unregister(item: Item) -> io::Result<()> {
    if crate::platform::OS_KIND == OsKind::Windows {
        if !is_registered(item) {
            return Ok(());
        }
        return reg(&["delete", RUN_KEY, "/v", run_name(item), "/f"]);
    }
    // 내용은 치우는 데 쓰이지 않는다 — 자리만 맞으면 된다.
    let entry = entry(crate::platform::OS_KIND, item, &user_home()?, "", &[])
        .ok_or(io::ErrorKind::Unsupported)?;
    remove_entry(&entry)
}

/// 등록돼 있는가(OS의 자리를 본다 — 밖에서 지웠으면 꺼진 것이다).
pub fn is_registered(item: Item) -> bool {
    if crate::platform::OS_KIND == OsKind::Windows {
        return reg(&["query", RUN_KEY, "/v", run_name(item)]).is_ok();
    }
    user_home()
        .ok()
        .and_then(|home| entry(crate::platform::OS_KIND, item, &home, "", &[]))
        .is_some_and(|e| entry_exists(&e))
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// `reg.exe`를 돌린다(콘솔 창 없이 — 깔때기 `background_command`). 실패 코드면 `Err`.
fn reg(args: &[&str]) -> io::Result<()> {
    let status = crate::platform::background_command(Path::new("reg"))
        .args(args)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "reg {} failed ({status})",
            args[0]
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn each_os_keeps_the_two_items_in_their_own_user_level_places() {
        let home = Path::new("/u/me");
        let at = |os, item| entry(os, item, home, "/opt/x/prog", &[]).map(|e| e.path);
        assert_eq!(
            at(OsKind::MacOs, Item::Agent),
            Some(home.join("Library/LaunchAgents/com.sosomlab.nexa-link.plist"))
        );
        assert_eq!(
            at(OsKind::MacOs, Item::Window),
            Some(home.join("Library/LaunchAgents/com.sosomlab.nexa-link.ui.plist"))
        );
        assert_eq!(
            at(OsKind::Xdg, Item::Agent),
            Some(home.join(".config/systemd/user/nexa-link.service"))
        );
        assert_eq!(
            at(OsKind::Xdg, Item::Window),
            Some(home.join(".config/autostart/nexa-link-ui.desktop"))
        );
        assert_eq!(at(OsKind::Windows, Item::Agent), None);
        // Linux의 에이전트만 연결이 딸린다(systemctl --user enable과 같은 자리).
        let agent = entry(OsKind::Xdg, Item::Agent, home, "/p", &[]).expect("entry");
        assert_eq!(
            agent.link,
            Some(home.join(".config/systemd/user/default.target.wants/nexa-link.service"))
        );
        assert_ne!(run_name(Item::Agent), run_name(Item::Window));
    }

    #[test]
    fn the_agent_entry_is_the_printed_definition_and_the_window_entry_runs_the_window() {
        let args = words(&["--home", "/u/me/My Home"]);
        let agent = entry(
            OsKind::MacOs,
            Item::Agent,
            Path::new("/u"),
            "/opt/n/nexa-link",
            &args,
        )
        .expect("entry");
        assert_eq!(
            agent.text,
            autostart::definition(OsKind::MacOs, "/opt/n/nexa-link", &args)
        );
        assert!(agent.text.contains("<string>expose</string>"));
        let win = entry(
            OsKind::MacOs,
            Item::Window,
            Path::new("/u"),
            "/opt/n/a&b/nexa-link-ui",
            &words(&["--hidden"]),
        )
        .expect("entry");
        assert!(win
            .text
            .contains("<string>/opt/n/a&amp;b/nexa-link-ui</string>"));
        assert!(win.text.contains("<string>--hidden</string>"));
        assert!(win.text.contains("<key>RunAtLoad</key>"));
        assert!(
            !win.text.contains("KeepAlive"),
            "a closed window stays closed"
        );
        let desk = entry(
            OsKind::Xdg,
            Item::Window,
            Path::new("/u"),
            "/opt/my apps/nexa-link-ui",
            &words(&["--home", "/u/100%$x"]),
        )
        .expect("entry");
        assert!(desk
            .text
            .contains("Exec=\"/opt/my apps/nexa-link-ui\" \"--home\" \"/u/100%%\\$x\"\n"));
        assert!(desk.text.contains("Terminal=false"));
    }

    #[test]
    fn a_run_value_quotes_every_word_and_refuses_what_it_cannot_write() {
        assert_eq!(
            run_value(
                r"C:\Program Files\Nexa Link\nexa-link.exe",
                &words(&["expose", "--home", r"C:\a b"])
            ),
            Some(
                r#""C:\Program Files\Nexa Link\nexa-link.exe" "expose" "--home" "C:\a b""#
                    .to_owned()
            )
        );
        assert_eq!(run_value("a\"b", &[]), None);
        assert_eq!(run_value("ok", &words(&["C:\\dir\\"])), None);
        assert_eq!(run_value("ok", &words(&["line\nbreak"])), None);
        assert_eq!(run_value("", &[]), None);
    }

    #[test]
    fn a_development_build_is_never_registered() {
        for dev in [
            "/w/target/debug/nexa-link",
            "/w/target/ui/x/../../target/release/nexa-link-ui",
        ] {
            assert!(is_dev_build(Path::new(dev)), "{dev}");
        }
        for real in [
            "/opt/nexa-link/bin/nexa-link",
            "/u/target/nexa-link",
            "/u/debug/nexa-link",
        ] {
            assert!(!is_dev_build(Path::new(real)), "{real}");
        }
        let refused = register(Item::Window, Path::new("/w/target/debug/nexa-link-ui"), &[]);
        assert_eq!(
            refused.map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidInput)
        );
    }

    /// 가짜 사용자 폴더에 두고 치운다(실제 로그인 항목은 건드리지 않는다).
    #[cfg(unix)]
    #[test]
    fn an_entry_is_written_replaced_and_removed_in_a_sandbox() {
        let home = std::env::temp_dir().join(format!("nlink-login-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let make = |exe: &str| entry(OsKind::Xdg, Item::Agent, &home, exe, &[]).expect("entry");
        let first = make("/opt/a/nexa-link");
        assert!(!entry_exists(&first));
        write_entry(&first).expect("write");
        assert!(entry_exists(&first));
        assert!(!first.path.with_extension("partial").exists());
        let link = first.link.clone().expect("link");
        assert_eq!(std::fs::read_link(&link).expect("link target"), first.path);
        // 프로그램이 옮겨졌다 — 덮어쓴다.
        let moved = make("/opt/b/nexa-link");
        write_entry(&moved).expect("rewrite");
        assert!(std::fs::read_to_string(&moved.path)
            .expect("read")
            .contains("/opt/b/nexa-link"));
        // 연결만 지워졌으면 꺼진 것이다.
        std::fs::remove_file(&link).expect("unlink");
        assert!(!entry_exists(&moved));
        write_entry(&moved).expect("again");
        remove_entry(&moved).expect("remove");
        assert!(!moved.path.exists() && link.symlink_metadata().is_err());
        remove_entry(&moved).expect("removing twice is fine");
        let _ = std::fs::remove_dir_all(&home);
    }
}
