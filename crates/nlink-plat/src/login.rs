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
/// `config` = Linux의 사용자 설정 폴더(`XDG_CONFIG_HOME` · 없으면 `~/.config` — [`config_dir`]). systemd와
/// 데스크톱이 읽는 자리가 그곳이다. 다른 OS에서는 쓰이지 않는다.
pub fn entry(
    os: OsKind,
    item: Item,
    user_home: &Path,
    config: &Path,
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
            let units = config.join("systemd/user");
            Some(Entry {
                path: units.join("nexa-link.service"),
                text: autostart::definition(os, exe, args),
                link: Some(units.join("default.target.wants/nexa-link.service")),
            })
        }
        (OsKind::Xdg, Item::Window) => Some(Entry {
            path: config.join("autostart/nexa-link-ui.desktop"),
            text: window_desktop(exe, args),
            link: None,
        }),
    }
}

/// Linux의 사용자 설정 폴더: `XDG_CONFIG_HOME`(절대 경로일 때만 — 규격이 상대 경로를 무시하라고 한다) →
/// `~/.config`.
pub fn config_dir(user_home: &Path, xdg_config_home: Option<&std::ffi::OsStr>) -> PathBuf {
    xdg_config_home
        .map(Path::new)
        .filter(|dir| dir.is_absolute())
        .map_or_else(|| user_home.join(".config"), Path::to_path_buf)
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
///
/// 규격(Desktop Entry · Exec key)은 **문자열 이스케이프를 인용 규칙보다 먼저** 푼다. 인용 안에서 역슬래시를
/// 앞에 붙여야 하는 글자(큰따옴표 · 역따옴표 · `$` · 역슬래시)는 그 역슬래시가 문자열 단계에서 한 번 더
/// 풀리므로 파일에는 두 겹으로 적는다: `$` 앞에 역슬래시 둘 · 역슬래시 하나는 넷.
fn desktop_word(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str(r"\\");
                out.push(c);
            }
            '\\' => out.push_str(r"\\\\"),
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

/// Windows가 `Run` 값으로 받는 명령줄의 길이 상한(글자 — Microsoft Learn "Run and RunOnce Registry Keys").
pub const RUN_VALUE_MAX: usize = 260;

/// Windows `Run` 값: `"프로그램" "인자"…`. 적을 수 없으면 까닭(영어)을 돌려준다 — 안전하게 적을 수 없는
/// 글자(큰따옴표 · 제어 문자 · 역슬래시로 끝나는 값은 닫는 따옴표를 글자로 바꾼다)나 상한을 넘는 길이.
pub fn run_value(exe: &str, args: &[String]) -> Result<String, &'static str> {
    let word = |text: &str| {
        let bad = text.contains(|c: char| c == '"' || c.is_control()) || text.ends_with('\\');
        if bad || text.is_empty() {
            Err("the program path or an option has a character that cannot be written to the Run key")
        } else {
            Ok(format!("\"{text}\""))
        }
    };
    let mut words = vec![word(exe)?];
    for arg in args {
        words.push(word(arg)?);
    }
    let value = words.join(" ");
    if value.encode_utf16().count() > RUN_VALUE_MAX {
        return Err(
            "the command is longer than the 260 characters Windows accepts in the Run key; \
             use a shorter program path or settings folder, or put the options in settings.conf",
        );
    }
    Ok(value)
}

/// cargo 산출물 폴더(`target` 아래 두 칸 안의 `debug` · `release`) 아래의 프로그램인가 —
/// `target/debug` · `target/<대상 또는 따로 둔 폴더>/release`(교차 빌드 · 이 저장소의 창 = `target/ui/debug`).
pub fn is_dev_build(exe: &Path) -> bool {
    let parts: Vec<&str> = exe
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    parts.iter().enumerate().any(|(i, part)| {
        *part == "target"
            && parts[i + 1..]
                .iter()
                .take(2)
                .any(|next| matches!(*next, "debug" | "release"))
    })
}

/// 등록물을 둔다(있으면 덮어쓴다 — 프로그램이 옮겨졌으면 새 경로로). 돌려주는 것 = **내용이 다른 것을
/// 덮었는가**(그 자리는 `autostart`가 안내하는 손 등록 자리와 같다 — 사용자가 고쳐 둔 정의일 수 있다).
pub fn write_entry(entry: &Entry) -> io::Result<bool> {
    let replaced = std::fs::read(&entry.path).is_ok_and(|old| old != entry.text.as_bytes());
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
    Ok(replaced)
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

fn here(user_home: &Path) -> PathBuf {
    config_dir(user_home, std::env::var_os("XDG_CONFIG_HOME").as_deref())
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

/// 제어 문자(줄바꿈 · 탭 …)가 든 경로 · 옵션은 어느 OS의 정의에도 적지 않는다(정의가 한 줄을 넘어간다).
fn plain(exe: &str, args: &[String]) -> io::Result<()> {
    if std::iter::once(exe)
        .chain(args.iter().map(String::as_str))
        .any(|word| word.contains(char::is_control))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the program path or an option has a control character (a line break or a tab)",
        ));
    }
    Ok(())
}

/// 로그인할 때 `exe`를 띄우게 등록한다. `args`의 뜻은 [`entry`]와 같다(에이전트면 `expose` 뒤).
/// 돌려주는 것 = 내용이 다른 등록물을 덮었으면 그 자리(사용자가 손으로 둔 정의였을 수 있다 — 알릴 것).
pub fn register(item: Item, exe: &Path, args: &[String]) -> io::Result<Option<PathBuf>> {
    if is_dev_build(exe) {
        return Err(dev_build());
    }
    let exe = text(exe)?;
    plain(exe, args)?;
    if crate::platform::OS_KIND == OsKind::Windows {
        let mut all = Vec::new();
        if item == Item::Agent {
            all.push("expose".to_owned());
        }
        all.extend(args.iter().cloned());
        return register_run(item, exe, &all).map(|()| None);
    }
    let home = user_home()?;
    let entry = entry(
        crate::platform::OS_KIND,
        item,
        &home,
        &here(&home),
        exe,
        args,
    )
    .ok_or(io::ErrorKind::Unsupported)?;
    Ok(write_entry(&entry)?.then_some(entry.path))
}

/// 지금 등록돼 있는 것이 `exe` · `args`로 적을 것과 **다른가** — 다르면 그 자리. 없으면 `None`.
/// 끄기 전에 본다: 그 자리는 손으로 둔 정의의 자리와 같아서, 지우면 거기 적어 둔 옵션이 사라진다.
/// Windows(레지스트리 값)는 견주지 않는다 — 언제나 `None`.
pub fn differs(item: Item, exe: &Path, args: &[String]) -> Option<PathBuf> {
    let home = user_home().ok()?;
    let entry = entry(
        crate::platform::OS_KIND,
        item,
        &home,
        &here(&home),
        exe.to_str()?,
        args,
    )?;
    std::fs::read(&entry.path)
        .is_ok_and(|old| old != entry.text.as_bytes())
        .then_some(entry.path)
}

/// Windows: `program`이 대신 띄우게 등록한다 — 콘솔 프로그램인 에이전트를 `Run`에 바로 적으면 로그인해 있는
/// 동안 까만 창이 떠 있다. 창 프로그램(콘솔이 없다)이 `--start-agent`로 조용히 띄운다.
pub fn register_command(item: Item, program: &Path, args: &[String]) -> io::Result<()> {
    if is_dev_build(program) {
        return Err(dev_build());
    }
    register_run(item, text(program)?, args)
}

fn register_run(item: Item, exe: &str, args: &[String]) -> io::Result<()> {
    let value =
        run_value(exe, args).map_err(|why| io::Error::new(io::ErrorKind::InvalidInput, why))?;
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
    let home = user_home()?;
    let entry = entry(crate::platform::OS_KIND, item, &home, &here(&home), "", &[])
        .ok_or(io::ErrorKind::Unsupported)?;
    remove_entry(&entry)
}

/// 등록돼 있는가 — 등록물(파일 · 값)이 있는지만 본다. 밖에서 지웠으면 꺼진 것으로 보이지만, OS 설정에서
/// 꺼 둔 것(macOS의 로그인 항목 · Windows 작업 관리자의 시작 앱)은 알지 못한다.
pub fn is_registered(item: Item) -> bool {
    if crate::platform::OS_KIND == OsKind::Windows {
        return reg(&["query", RUN_KEY, "/v", run_name(item)]).is_ok();
    }
    user_home()
        .ok()
        .and_then(|home| entry(crate::platform::OS_KIND, item, &home, &here(&home), "", &[]))
        .is_some_and(|e| entry_exists(&e))
}

/// 등록물의 글에서 띄울 프로그램의 경로를 읽는다(순수) — 이 모듈과 [`autostart::definition`]이 적는 모양만
/// 안다. 손으로 고쳐 모양이 다르면 `None`(모른다 — 없어졌다고 말하지 않는다).
/// macOS = `ProgramArguments`의 첫 `<string>` · Linux = `ExecStart=` · `Exec=` 줄의 첫 칸.
pub fn program_in(os: OsKind, item: Item, text: &str) -> Option<String> {
    match (os, item) {
        (OsKind::Windows, _) => None,
        (OsKind::MacOs, _) => {
            let rest = text.split_once("<key>ProgramArguments</key>")?.1;
            let word = rest.split_once("<string>")?.1.split_once("</string>")?.0;
            xml_text(word)
        }
        (OsKind::Xdg, Item::Agent) => {
            quoted(line_value(text, "ExecStart=")?, &SYSTEMD_ESCAPES, "\\%$")
        }
        (OsKind::Xdg, Item::Window) => {
            quoted(line_value(text, "Exec=")?, &DESKTOP_ESCAPES, "\\%$`")
        }
    }
}

/// `systemd_word` · `desktop_word`가 풀어 쓴 것과 그 본디 글자(긴 것부터 견준다).
const SYSTEMD_ESCAPES: [(&str, char); 4] =
    [("\\\\", '\\'), ("\\\"", '"'), ("%%", '%'), ("$$", '$')];
const DESKTOP_ESCAPES: [(&str, char); 5] = [
    ("\\\\\\\\", '\\'),
    ("\\\\\"", '"'),
    ("\\\\`", '`'),
    ("\\\\$", '$'),
    ("%%", '%'),
];

/// `xml`이 풀어 쓴 셋만 되돌린다 — 그 밖의 표기(`&apos;` · `&#39;` …)가 있으면 모른다(`None`).
fn xml_text(word: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = word;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let (c, tail) = [("amp;", '&'), ("lt;", '<'), ("gt;", '>')]
            .iter()
            .find_map(|(name, c)| after.strip_prefix(name).map(|tail| (*c, tail)))?;
        out.push(c);
        rest = tail;
    }
    out.push_str(rest);
    Some(out)
}

fn line_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| line.strip_prefix(key))
}

/// 큰따옴표로 감싼 첫 칸을 풀어 읽는다. 따옴표로 시작하지 않거나 닫히지 않으면, 또는 손으로 적은 표기
/// (지정자 · 변수 · 다른 `\` 표기)가 있으면 `None`.
fn quoted(value: &str, escapes: &[(&str, char)], unknown: &str) -> Option<String> {
    let mut rest = value.strip_prefix('"')?;
    let mut out = String::new();
    'next: loop {
        for (written, c) in escapes {
            if let Some(after) = rest.strip_prefix(written) {
                out.push(*c);
                rest = after;
                continue 'next;
            }
        }
        let c = rest.chars().next()?;
        if c == '"' {
            return Some(out);
        }
        // 우리가 풀어 쓴 것 말고 뜻이 있는 글자(`%h` · `$VAR` · `\x20` …)는 읽을 줄 모른다.
        if unknown.contains(c) {
            return None;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
}

/// `reg query`가 찍은 글에서 `Run` 값의 프로그램 경로를 읽는다(순수 · [`run_value`]가 적는 모양 `"프로그램" …`).
/// ASCII가 아닌 글자가 있으면 `None` — `reg.exe`는 콘솔 코드 페이지로 찍어, 그런 경로는 믿을 수 없다.
pub fn program_in_run_query(output: &str) -> Option<String> {
    let value = output.split_once("REG_SZ")?.1.trim();
    let word = value.strip_prefix('"')?.split_once('"')?.0;
    (word.is_ascii() && !word.is_empty()).then(|| word.to_owned())
}

/// 로그인 항목이 가리키는 프로그램이 **이제 없는가** — 있으면 그 경로. 포터블 폴더를 옮기거나 지우면 항목은
/// 옛 경로를 가리킨 채 남고, 로그인할 때 조용히 아무것도 뜨지 않는다. 등록돼 있지 않거나, 경로를 읽지 못했거나,
/// 프로그램이 그 자리에 있으면 `None`.
pub fn lost_program(item: Item) -> Option<PathBuf> {
    let os = crate::platform::OS_KIND;
    let program = if os == OsKind::Windows {
        program_in_run_query(&reg_output(&["query", RUN_KEY, "/v", run_name(item)])?)?
    } else {
        let home = user_home().ok()?;
        let entry = entry(os, item, &home, &here(&home), "", &[])?;
        if !entry_exists(&entry) {
            return None;
        }
        program_in(os, item, &std::fs::read_to_string(&entry.path).ok()?)?
    };
    let path = PathBuf::from(program);
    // 상대 이름(손으로 적은 `nexa-link`)은 OS가 다른 데서 찾는다 — 지금 폴더에 없다고 "없다"가 아니다.
    if !path.is_absolute() {
        return None;
    }
    // 읽을 수 없는 자리(권한)는 없다고 말하지 않는다 — "없다"가 확실할 때만.
    matches!(path.try_exists(), Ok(false)).then_some(path)
}

/// `reg.exe`가 찍은 글(실패 코드 · UTF-8이 아닌 출력이면 `None`).
fn reg_output(args: &[&str]) -> Option<String> {
    let out = crate::platform::background_command(&reg_exe())
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn reg_exe() -> PathBuf {
    // 이름만으로 부르지 않는다 — 프로그램을 찾는 차례에 이 프로그램이 든 폴더가 먼저 올 수 있다(내려받기
    // 폴더에서 쓰는 포터블 옆에 놓인 `reg.exe`가 돌게 된다).
    let system = std::env::var_os("SystemRoot")
        .filter(|root| !root.is_empty())
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    system.join("System32").join("reg.exe")
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// `reg.exe`를 돌린다(콘솔 창 없이 — 깔때기 `background_command`). 실패 코드면 `Err`.
fn reg(args: &[&str]) -> io::Result<()> {
    let status = crate::platform::background_command(&reg_exe())
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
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
    /// 등록물에 적은 프로그램 경로를 도로 읽는다 — 풀어 쓴 글자가 있어도 같은 경로가 나온다(다르게 읽으면
    /// 멀쩡한 항목을 "프로그램이 없다"고 알리게 된다). 모르는 모양은 `None`.
    #[test]
    fn the_program_written_to_a_login_item_reads_back_the_same() {
        let home = Path::new("/h");
        let config = Path::new("/h/.config");
        let args = ["--home".to_owned(), "/h/a \"b\"".to_owned()];
        for exe in [
            "/opt/nexa link/nexa-link",
            "/x/100%/$HOME/a&b<c>/`q`/back\\slash/\"quoted\"",
            "/한글/폴더/nexa-link",
        ] {
            for os in [OsKind::MacOs, OsKind::Xdg] {
                for item in [Item::Agent, Item::Window] {
                    let entry = entry(os, item, home, config, exe, &args).expect("entry");
                    assert_eq!(
                        program_in(os, item, &entry.text).as_deref(),
                        Some(exe),
                        "{os:?} {item:?}\n{}",
                        entry.text
                    );
                }
            }
        }
        assert_eq!(
            program_in(OsKind::Xdg, Item::Agent, "ExecStart=/bin/x expose\n"),
            None
        );
        assert_eq!(
            program_in(OsKind::Xdg, Item::Window, "Exec=\"/bin/x\n"),
            None
        );
        assert_eq!(program_in(OsKind::MacOs, Item::Agent, "<plist/>"), None);
        // 손으로 고친 정의의 표기는 읽을 줄 모른다 — 틀리게 읽어 "없다"고 알리지 않는다.
        let plist = |word: &str| {
            format!("<key>ProgramArguments</key><array><string>{word}</string></array>")
        };
        assert_eq!(
            program_in(OsKind::MacOs, Item::Agent, &plist("/a&apos;b/x")),
            None
        );
        assert_eq!(
            program_in(OsKind::MacOs, Item::Agent, &plist("/a&#39;b/x")),
            None
        );
        assert_eq!(
            program_in(OsKind::MacOs, Item::Agent, &plist("/a&amp;b/x")).as_deref(),
            Some("/a&b/x")
        );
        for line in [
            "\"%h/bin/x\"",
            "\"/opt/%u/x\"",
            "\"/opt/$USER/x\"",
            "\"/opt/a\\x20b/x\"",
        ] {
            assert_eq!(
                program_in(
                    OsKind::Xdg,
                    Item::Agent,
                    &format!("ExecStart={line} expose\n")
                ),
                None,
                "{line}"
            );
        }
        assert_eq!(
            program_in(OsKind::Xdg, Item::Window, "Exec=\"/opt/%f/x\"\n"),
            None
        );
        assert_eq!(
            program_in(OsKind::Windows, Item::Agent, "\"C:\\x.exe\""),
            None
        );
    }

    #[test]
    fn the_program_of_a_run_value_is_read_from_what_reg_prints() {
        let value = run_value(
            r"C:\Tools\Nexa Link\nexa-link-ui.exe",
            &["--hidden".to_owned()],
        )
        .expect("value");
        let printed = format!(
            "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\r\n    Nexa Link Window    REG_SZ    {value}\r\n\r\n"
        );
        assert_eq!(
            program_in_run_query(&printed).as_deref(),
            Some(r"C:\Tools\Nexa Link\nexa-link-ui.exe")
        );
        // 콘솔 코드 페이지로 찍힌 글자는 믿지 않는다 · 따옴표 없는 값(손으로 적은 것)은 모른다.
        assert_eq!(
            program_in_run_query("    x    REG_SZ    \"C:\\사용자\\a.exe\"\r\n"),
            None
        );
        assert_eq!(
            program_in_run_query("    x    REG_SZ    C:\\a.exe --hidden\r\n"),
            None
        );
        assert_eq!(program_in_run_query("ERROR: not found"), None);
    }

    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn each_os_keeps_the_two_items_in_their_own_user_level_places() {
        let home = Path::new("/u/me");
        let config = config_dir(home, None);
        let at = |os, item| entry(os, item, home, &config, "/opt/x/prog", &[]).map(|e| e.path);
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
        let agent = entry(OsKind::Xdg, Item::Agent, home, &config, "/p", &[]).expect("entry");
        assert_eq!(
            agent.link,
            Some(home.join(".config/systemd/user/default.target.wants/nexa-link.service"))
        );
        assert_ne!(run_name(Item::Agent), run_name(Item::Window));
        // 설정 폴더를 옮겨 둔 사용자는 systemd와 데스크톱이 읽는 그 자리에(유닉스에서만 본다 — Windows에서는
        // 드라이브 없는 "/x/cfg"가 절대 경로가 아니고, 이 값은 Linux에서만 뜻이 있다).
        #[cfg(unix)]
        {
            let moved = config_dir(home, Some(std::ffi::OsStr::new("/x/cfg")));
            assert_eq!(
                entry(OsKind::Xdg, Item::Window, home, &moved, "/p", &[]).map(|e| e.path),
                Some(PathBuf::from("/x/cfg/autostart/nexa-link-ui.desktop"))
            );
        }
        // 상대 경로는 규격대로 무시한다.
        assert_eq!(
            config_dir(home, Some(std::ffi::OsStr::new("cfg"))),
            home.join(".config")
        );
    }

    #[test]
    fn the_agent_entry_is_the_printed_definition_and_the_window_entry_runs_the_window() {
        let (home, config) = (Path::new("/u"), Path::new("/u/.config"));
        let args = words(&["--home", "/u/me/My Home"]);
        let agent = entry(
            OsKind::MacOs,
            Item::Agent,
            home,
            config,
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
            home,
            config,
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
            home,
            config,
            "/opt/my apps/nexa-link-ui",
            &words(&["--home", r#"/u/100%$x\y"z`"#]),
        )
        .expect("entry");
        // 문자열 이스케이프가 먼저 풀리므로 두 겹: $ → \\$ · \ → \\\\ · " → \\" · ` → \\`.
        assert!(
            desk.text.contains(
                r#"Exec="/opt/my apps/nexa-link-ui" "--home" "/u/100%%\\$x\\\\y\\"z\\`""#
            ),
            "{}",
            desk.text
        );
        assert!(desk.text.contains("Terminal=false"));
    }

    #[test]
    fn a_run_value_quotes_every_word_and_refuses_what_it_cannot_write() {
        assert_eq!(
            run_value(
                r"C:\Program Files\Nexa Link\nexa-link.exe",
                &words(&["expose", "--home", r"C:\a b"])
            ),
            Ok(
                r#""C:\Program Files\Nexa Link\nexa-link.exe" "expose" "--home" "C:\a b""#
                    .to_owned()
            )
        );
        assert!(run_value("a\"b", &[]).is_err());
        assert!(run_value("ok", &words(&["C:\\dir\\"])).is_err());
        assert!(run_value("ok", &words(&["line\nbreak"])).is_err());
        assert!(run_value("", &[]).is_err());
        // 상한까지는 받고, 한 글자 넘으면 까닭과 함께 거절한다.
        let fits = "x".repeat(RUN_VALUE_MAX - 2);
        assert_eq!(run_value(&fits, &[]).map(|v| v.len()), Ok(RUN_VALUE_MAX));
        assert!(run_value(&format!("{fits}x"), &[]).is_err_and(|why| why.contains("260")));
    }

    #[test]
    fn a_development_build_is_never_registered() {
        for dev in [
            "/w/target/debug/nexa-link",
            "/w/target/release/nexa-link",
            // 이 저장소의 창 · 교차 빌드.
            "/w/target/ui/debug/nexa-link-ui",
            "/w/target/x86_64-apple-darwin/release/nexa-link",
        ] {
            assert!(is_dev_build(Path::new(dev)), "{dev}");
        }
        for real in [
            "/opt/nexa-link/bin/nexa-link",
            "/u/target/nexa-link",
            "/u/debug/nexa-link",
            "/u/target/a/b/release/nexa-link",
        ] {
            assert!(!is_dev_build(Path::new(real)), "{real}");
        }
        let refused = register(
            Item::Window,
            Path::new("/w/target/ui/debug/nexa-link-ui"),
            &[],
        );
        assert_eq!(
            refused.map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidInput)
        );
        // 줄바꿈이 든 옵션은 어느 OS의 정의에도 적지 않는다.
        let broken = register(
            Item::Agent,
            Path::new("/opt/n/nexa-link"),
            &words(&["a\nb"]),
        );
        assert_eq!(
            broken.map_err(|e| e.kind()),
            Err(io::ErrorKind::InvalidInput)
        );
    }

    /// 가짜 사용자 폴더에 두고 치운다(실제 로그인 항목은 건드리지 않는다).
    #[cfg(unix)]
    #[test]
    fn an_entry_is_written_replaced_and_removed_in_a_sandbox() {
        let home = std::env::temp_dir().join(format!("nlink-login-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let config = config_dir(&home, None);
        let make =
            |exe: &str| entry(OsKind::Xdg, Item::Agent, &home, &config, exe, &[]).expect("entry");
        let first = make("/opt/a/nexa-link");
        assert!(!entry_exists(&first));
        assert!(!write_entry(&first).expect("write"), "nothing was there");
        assert!(
            !write_entry(&first).expect("same"),
            "the same text is not a replacement"
        );
        assert!(entry_exists(&first));
        assert!(!first.path.with_extension("partial").exists());
        let link = first.link.clone().expect("link");
        assert_eq!(std::fs::read_link(&link).expect("link target"), first.path);
        // 프로그램이 옮겨졌다 — 덮어쓰고, 다른 것을 덮었다고 알린다.
        let moved = make("/opt/b/nexa-link");
        assert!(write_entry(&moved).expect("rewrite"));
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
