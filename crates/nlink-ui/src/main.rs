//! `nexa-link-ui` — Nexa Link의 창(M8 첫 조각 · DR-8 · DR-9 · DR-18).
//!
//! 에이전트(`nexa-link expose`)의 **제어 통로로만** 동작한다: 터널 내부를 모르고, 명령줄 `status` ·
//! `allowed`가 보여 주는 것과 같은 정보를 창에 그리고, 버튼은 명령줄 `stop` · `revoke`와 같은 요청을 보낸다.
//! 창에만 있는 기능은 없다.
//!
//!   nexa-link-ui [--home <dir> | --system]     창을 띄운다
//!   nexa-link-ui --dump [--home <dir> | --system]   창 없이 같은 내용을 글로 찍고 끝난다(시험 · 스크립트용)
//!   nexa-link-ui --frames <n> [--hold-secs <s>] [--settings] [--home <dir> | --system]   창을 띄워 n장을 그리고(s초 띄워 둔 뒤) 스스로 끝난다(시험용 · debug 빌드에만
//!                                                          — 일회용 CI 러너에서 창이 실제로 뜨고 그려지는지 본다)
//!   nexa-link-ui --press <n> [--home <dir> | --system]   창 없이 덤프의 n번째 버튼이 하는 일을 한다(시험용 · debug 빌드에만)
// Windows에서 까만 콘솔 창을 함께 띄우지 않는다(표준 출력을 다른 곳으로 돌리면 `--dump`는 그대로 찍힌다).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod adddev;
mod alpha;
mod i18n;
mod model;
mod ostheme;
mod picker;
mod portable;
mod prefs;
mod registry;
mod settings;
mod tray;
mod view;
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nlink_plat::{home, platform};

use i18n::{t, tf, Msg};

const USAGE_TEXT: &str =
    "usage: nexa-link-ui [--dump] [--set <key>=<value>] [--home <dir> | --system]
       nexa-link-ui --export <file> | --import <file> [--home <dir> | --system]
       nexa-link-ui --start-agent [--home <dir>]

  --dump         print what the window would show and exit (no window)
  --home <dir>   settings folder of the agent to watch
                 (default: NLINK_HOME, then a 'nexa-link-data' folder beside
                 this program, then the per-user folder)
  --system       watch the device-wide agent (the installed service)
  --set <key>=<value>
                 change a setting of the window and exit (no window); the
                 same settings as the Settings window:
{SET_KEYS}  --export <file>
                 write the settings of the window to a JSON file and exit
                 ('-' prints them); the tunnel's settings.conf is not part of it.
                 Like the shell's '>', an existing file is overwritten and a
                 link is followed; only the window's own ui.conf is refused
  --import <file>
                 read such a file into the settings of the window and exit; keys
                 this version does not know and values it does not accept are
                 skipped and named
  --no-tray      no tray icon; closing the window quits
                 (with a tray icon, closing only hides the window
                 unless ui.close_to_tray is off)
  --hidden       start with only the tray icon (the window opens from it); this is
                 how the window starts at login when you switch that on in Settings
  --start-agent  start 'nexa-link expose' for the folder unless it is already
                 running, and exit (no window)
";

/// 표준 출력에 한 줄 — 쓰지 못해도 죽지 않는다. `println!`은 받는 쪽이 파이프를 먼저 닫으면 패닉한다
/// (형제 저장소에서 PowerShell 파이프로 겪은 것). 창 프로그램은 출력이 없는 채로도 일을 마쳐야 한다.
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}

/// 줄바꿈을 붙이지 않는 것(`--help` · `--dump`의 여러 줄 — 같은 까닭으로 쓰기 실패를 무시한다).
fn say_text(text: &str) {
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(text.as_bytes());
}

/// 명령줄에서 읽은 것.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    dump: bool,
    press: Option<usize>,
    frames: Option<u32>,
    hold_secs: u64,
    /// 다 그린 뒤 창을 숨긴 채 띄워 둔다(`--then-hide` · 시험용 — 숨긴 창의 메모리를 잰다).
    then_hide: bool,
    /// 설정 창을 연 채로 띄운다(`--settings` · 시험용 — `--frames`와 함께).
    settings: bool,
    home: Option<String>,
    system: bool,
    no_tray: bool,
    hidden: bool,
    start_agent: bool,
    /// `--set`으로 바꿀 설정(키, 값).
    set: Option<(String, String)>,
    /// `--export` · `--import`의 파일(`-` = 표준 출력 — 내보내기만).
    export: Option<String>,
    import: Option<String>,
}

fn parse(args: &[&str]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match *arg {
            "--dump" => out.dump = true,
            "--system" => out.system = true,
            "--no-tray" => out.no_tray = true,
            "--hidden" => out.hidden = true,
            "--start-agent" => out.start_agent = true,
            "--set" => {
                let pair = it.next().ok_or("--set needs <key>=<value>")?;
                if out.set.is_some() {
                    return Err("--set takes one setting at a time".to_owned());
                }
                let (key, value) = pair
                    .split_once('=')
                    .ok_or_else(|| format!("'{pair}' is not <key>=<value>"))?;
                out.set = Some((key.to_owned(), value.to_owned()));
            }
            "--export" => {
                let file = it.next().ok_or("--export needs a file ('-' prints)")?;
                out.export = Some((*file).to_owned());
            }
            "--import" => {
                let file = it.next().ok_or("--import needs a file")?;
                out.import = Some((*file).to_owned());
            }
            "--settings" if cfg!(debug_assertions) => out.settings = true,
            "--then-hide" if cfg!(debug_assertions) => out.then_hide = true,
            "--frames" if cfg!(debug_assertions) => {
                let n = it.next().ok_or("--frames needs a number")?;
                let n: u32 = n
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("'{n}' is not a number of frames (1 or more)"))?;
                out.frames = Some(n);
            }
            "--hold-secs" if cfg!(debug_assertions) => {
                let s = it.next().ok_or("--hold-secs needs a number")?;
                out.hold_secs = s
                    .parse()
                    .ok()
                    .filter(|s| *s <= 300)
                    .ok_or_else(|| format!("'{s}' is not a number of seconds (0 to 300)"))?;
            }
            // 시험용 — 배포 빌드에는 없다(덤프와 누름 사이에 목록이 바뀌면 n번째가 다른 줄이 된다).
            "--press" if cfg!(debug_assertions) => {
                let nth = it.next().ok_or("--press needs a button number")?;
                let nth: usize = nth
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("'{nth}' is not a button number (1 or more)"))?;
                out.press = Some(nth);
            }
            "--home" => {
                let dir = it.next().ok_or("--home needs a folder")?;
                out.home = Some((*dir).to_owned());
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    if u8::from(out.dump)
        + u8::from(out.press.is_some())
        + u8::from(out.frames.is_some())
        + u8::from(out.set.is_some())
        + u8::from(out.export.is_some())
        + u8::from(out.import.is_some())
        + u8::from(out.start_agent)
        > 1
    {
        return Err(
            "--dump, --press, --frames, --set, --export, --import and --start-agent cannot be used together"
                .to_owned(),
        );
    }
    if out.start_agent && out.system {
        return Err("--start-agent is not for the installed service (--system)".to_owned());
    }
    if out.hold_secs > 0 && out.frames.is_none() {
        return Err("--hold-secs needs --frames".to_owned());
    }
    if out.then_hide && out.frames.is_none() {
        return Err("--then-hide needs --frames".to_owned());
    }
    if out.settings && out.frames.is_none() {
        return Err("--settings needs --frames".to_owned());
    }
    if out.system && out.home.is_some() {
        return Err("--home and --system cannot be used together".to_owned());
    }
    Ok(out)
}

/// 볼 에이전트의 홈 폴더 — 명령줄 `nexa-link`와 같은 차례로 정한다(같은 에이전트를 가리키게).
fn home_dir(args: &Args) -> Result<PathBuf, String> {
    let env = |name: &str| std::env::var(name).ok();
    if args.system {
        return home::system_home(env, platform::OS_KIND)
            .ok_or_else(|| "cannot find the device-wide settings folder (ProgramData)".to_owned());
    }
    let portable = platform::program_path()
        .ok()
        .and_then(|exe| home::portable_home(&exe, |dir| dir.is_dir()));
    home::resolve_home(args.home.as_deref(), env, portable, platform::OS_KIND).ok_or_else(|| {
        "cannot find a settings folder; pass --home <dir> or set NLINK_HOME".to_owned()
    })
}

/// 창의 설정 파일 자리 — 보는 설정 폴더 안. 기기 공용 폴더(`--system`)는 일반 사용자가 쓸 수 없으므로
/// 그때는 이 사용자의 폴더에 둔다(없으면 설정 없이 기본값으로 뜬다).
fn prefs_path(args: &Args, home: &Path) -> Option<PathBuf> {
    if !args.system {
        return Some(home.join(prefs::FILE));
    }
    let env = |name: &str| std::env::var(name).ok();
    home::resolve_home(None, env, None, platform::OS_KIND).map(|dir| dir.join(prefs::FILE))
}

/// 도움말 — `--set`이 받는 키는 항목 표(`registry`)에서 나온다(설정 창과 같은 표).
fn usage() -> String {
    USAGE_TEXT.replace("{SET_KEYS}", &registry::set_help())
}

/// 명령 하나의 끝 — 못 했으면 까닭을 표준 오류에 적고 1로 끝난다.
fn done(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nexa-link-ui: {e}");
            ExitCode::from(1)
        }
    }
}

/// 창의 설정을 파일로 내보낸다(`-` = 표준 출력 · 설정 창의 Export와 같은 글).
fn export_prefs(path: Option<&Path>, file: &str) -> Result<(), String> {
    let path = path.ok_or("cannot find a settings folder for this user")?;
    // 읽지 못하는 설정 파일은 오류로 끝난다(기본값을 내보내고 잘 됐다고 하지 않는다). 읽히지만 쓰지 못한 줄은
    // 표준 오류로 알린다 — 그 항목은 기본값으로 나간다.
    let problems = if file == "-" {
        let (text, problems) = portable::export_text(path)?;
        say_text(&text);
        problems
    } else {
        let (count, problems) = portable::export_to(path, Path::new(file))?;
        say!("exported {count} settings to {file}");
        problems
    };
    for problem in &problems {
        eprintln!(
            "nexa-link-ui: {} - not used (exported as the default): {}",
            path.display(),
            portable::shown(problem)
        );
    }
    Ok(())
}

/// 파일의 설정을 창의 설정에 들인다(설정 창의 Import와 같은 일). 건너뛴 것은 표준 오류에 하나씩 적는다.
fn import_prefs(path: Option<&Path>, file: &str) -> Result<(), String> {
    let path = path.ok_or("cannot find a settings folder for this user")?;
    let (_, found) = portable::import_from(path, Path::new(file))?;
    for (key, value) in &found.changed {
        say!("{key} = {}", portable::shown(value));
    }
    for key in &found.unknown {
        eprintln!(
            "nexa-link-ui: skipped '{}': unknown setting",
            portable::shown(key)
        );
    }
    for (key, value) in &found.invalid {
        eprintln!(
            "nexa-link-ui: skipped '{}': '{}' is not accepted",
            portable::shown(key),
            portable::shown(value)
        );
    }
    say!(
        "imported {file}: {} changed, {} skipped ({})",
        found.changed.len(),
        found.skipped(),
        path.display()
    );
    Ok(())
}

/// 창의 설정 하나를 바꿔 저장한다(설정 화면과 같은 일 — 창 없이).
fn set_pref<'a>(path: Option<&'a Path>, key: &str, value: &str) -> Result<&'a Path, String> {
    let path = path.ok_or("cannot find a settings folder for this user")?;
    prefs::Prefs::update(path, &[(key, value)])?;
    Ok(path)
}

/// 제어 통로에 물어 상태를 만든다.
fn load(home: &Path) -> model::Model {
    model::Model::load(home, |request| platform::control_ask(home, request))
}

/// 버튼이 시킨 일을 한다 — 띄우기는 프로그램을 띄우고, 나머지는 제어 통로로 보낸다.
fn act(home: &Path, action: &model::Action, who: Option<&str>) -> Result<String, String> {
    if *action == model::Action::Start {
        return start_agent(home);
    }
    action.perform_as(who, |request| platform::control_ask(home, request))
}

/// 기기 공용 에이전트(`--system`)를 보는 중인가 — 그것은 OS의 서비스라 창이 띄우지 않는다.
static WATCHING_SYSTEM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 띄울 `nexa-link` 프로그램: 이 프로그램 옆의 것(설치본 · 포터블 묶음) → PATH의 것. debug 빌드는 그보다
/// 먼저 `NLINK_BIN`을 본다(개발 · 시험 — 배포 빌드는 환경 변수가 가리키는 프로그램을 띄우지 않는다).
fn agent_program() -> PathBuf {
    if cfg!(debug_assertions) {
        if let Some(bin) = std::env::var_os("NLINK_BIN").filter(|v| !v.is_empty()) {
            return PathBuf::from(bin);
        }
    }
    let name = if cfg!(windows) {
        "nexa-link.exe"
    } else {
        "nexa-link"
    };
    platform::program_path()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
        .filter(|beside| beside.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// 에이전트가 답하기를 기다리는 횟수 · 간격(합쳐 3초).
const START_TRIES: u32 = 30;
const START_WAIT: std::time::Duration = std::time::Duration::from_millis(100);

/// 에이전트를 띄운다(`nexa-link expose --home <이 폴더>`) — 창과 따로 돌고, 창이 끝나도 남는다.
fn start_agent(home: &Path) -> Result<String, String> {
    if WATCHING_SYSTEM.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(t(Msg::StartIsService).to_owned());
    }
    // 기다리는 동안 한 번 더 누르면 하나를 더 띄우게 되고(홈 잠금에 걸려 곧 끝난다) 그 "곧바로 끝났다"가
    // 먼저 띄운 것의 결과를 덮는다 — 띄우는 중에는 받지 않는다.
    use std::sync::atomic::Ordering;
    if STARTING.swap(true, Ordering::SeqCst) {
        return Err(t(Msg::StartUnderWay).to_owned());
    }
    let result = spawn_agent(home);
    STARTING.store(false, Ordering::SeqCst);
    result
}

/// 띄우는 중인가(한 번에 하나).
static STARTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn spawn_agent(home: &Path) -> Result<String, String> {
    let program = agent_program();
    let mut child = platform::background_command(&program)
        .arg("expose")
        .arg("--home")
        .arg(home)
        .spawn()
        .map_err(|e| tf(Msg::CouldNotRun, &[&program.display(), &e]))?;
    let mut ended = None;
    let mut answered = false;
    for _ in 0..START_TRIES {
        if let Ok(Some(status)) = child.try_wait() {
            ended = Some(status);
            break;
        }
        let status = nlink_core::control::Request::Status.encode();
        if platform::control_ask(home, &status).is_ok() {
            answered = true;
            break;
        }
        std::thread::sleep(START_WAIT);
    }
    // 끝난 자식을 거둬 준다(창이 떠 있는 동안 죽은 프로세스로 남지 않게).
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    match ended {
        // 까닭을 알 수 있으면 그것을 보인다(설정 파일이 틀린 경우) — 아니면 터미널에서 보라고 안내한다.
        Some(status) => Err(match why_it_ended(&program, home) {
            Some(why) => tf(Msg::EndedBecause, &[&why]),
            None => tf(Msg::EndedRightAway, &[&status]),
        }),
        // 어느 프로그램을 띄웠는지 보인다(PATH에서 찾았으면 다른 판일 수 있다).
        None if answered => Ok(tf(Msg::NowRunning, &[&program.display()])),
        // 띄웠지만 답을 받지 못했다 — 된 것으로 적지 않는다.
        None => Err(tf(Msg::StartedNoAnswer, &[&program.display()])),
    }
}

/// 에이전트가 곧바로 끝난 까닭을 찾는다. 에이전트의 표준 오류는 받지 않는다(뒤에서 오래 도는 프로그램이라
/// 파이프나 파일에 묶어 둘 수 없다) — 대신 같은 설정을 읽고 **곧 끝나는** `nexa-link config`를 돌려 그것이
/// 낸 오류를 본다. 설정 파일이 틀린 경우를 잡는다(Start는 설정 파일만으로 띄우므로 가장 흔한 까닭이다).
/// 그 밖의 까닭(포트가 쓰이는 중 · 폴더 권한)은 잡지 못한다 — `None`.
fn why_it_ended(program: &Path, home: &Path) -> Option<String> {
    let out = platform::background_command(program)
        .arg("config")
        .arg("--home")
        .arg(home)
        .stderr(std::process::Stdio::piped())
        .output()
        .ok()?;
    if out.status.success() {
        return None;
    }
    last_line(&String::from_utf8_lossy(&out.stderr))
}

/// 오류 글의 마지막 줄(프로그램 이름 머리는 떼고 · 화면에 올릴 만큼만).
fn last_line(stderr: &str) -> Option<String> {
    const MAX_CHARS: usize = 300;
    let line = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())?;
    let line = line.strip_prefix("nexa-link: ").unwrap_or(line);
    Some(line.chars().take(MAX_CHARS).collect())
}

use settings::{RelayPick, RelayState};

/// `nexa-link config`가 찍은 글에서 릴레이 고르기를 읽는다(순수). 스위치의 줄이 없으면(옛 판) `None`.
fn relay_state_in(config: &str) -> Option<RelayState> {
    let value = |key: &str| {
        config
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    let on = match value("net.public_relay")? {
        "on" => true,
        "off" => false,
        _ => return None,
    };
    Some(RelayState {
        on,
        own: value("net.relay").unwrap_or_default().to_owned(),
    })
}

fn relay_state_with(program: &Path, home: &Path) -> Option<RelayState> {
    let out = platform::background_command(program)
        .arg("config")
        .arg("--home")
        .arg(home)
        .stdout(std::process::Stdio::piped())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    relay_state_in(&String::from_utf8_lossy(&out.stdout))
}

/// 릴레이 고르기의 지금 상태 — 터널의 설정이라 `nexa-link config`에 묻는다(창은 그 파일을 읽지 않는다).
/// 알 수 없으면(프로그램이 없다 · 설정 파일이 틀렸다 · 옛 판) `None` — 콤보를 잠근다.
pub(crate) fn relay_state(home: &Path) -> Option<RelayState> {
    relay_state_with(&agent_program(), home)
}

/// 고른 릴레이를 터널의 설정으로 옮기면 무엇을 적는가(순수) — `nexa-link config --set`에 차례로 넘길
/// `<키>=<값>`. 공용 = 직접 정한 것을 비우고 스위치를 켠다 · 없음 = 스위치를 끄고 비운다 · 직접 넣은 주소 =
/// `net.relay`만(스위치는 그대로 둔다 — 직접 정한 릴레이가 있으면 쓰이지 않는다).
fn relay_sets(pick: &RelayPick) -> Vec<String> {
    match pick {
        RelayPick::Public => vec!["net.relay=".to_owned(), "net.public_relay=on".to_owned()],
        RelayPick::None => vec!["net.public_relay=off".to_owned(), "net.relay=".to_owned()],
        RelayPick::Own(url) => vec![format!("net.relay={url}")],
    }
}

fn config_set_with(program: &Path, home: &Path, pair: &str) -> Result<(), String> {
    let out = platform::background_command(program)
        .arg("config")
        .arg("--set")
        .arg(pair)
        .arg("--home")
        .arg(home)
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| tf(Msg::CouldNotRun, &[&program.display(), &e]))?;
    if out.status.success() {
        return Ok(());
    }
    Err(last_line(&String::from_utf8_lossy(&out.stderr)).unwrap_or_else(|| out.status.to_string()))
}

fn add_device_with(program: &Path, home: &Path, ask: &adddev::Ask) -> Result<String, String> {
    let out = platform::background_command(program)
        .args(adddev::allow_args(home, ask))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| {
            tf(
                Msg::AddFailed,
                &[&tf(Msg::CouldNotRun, &[&program.display(), &e])],
            )
        })?;
    if !out.status.success() {
        let why = last_line(&String::from_utf8_lossy(&out.stderr))
            .unwrap_or_else(|| out.status.to_string());
        return Err(tf(Msg::AddFailed, &[&why]));
    }
    let added = adddev::added_remark(&String::from_utf8_lossy(&out.stdout), ask);
    let Some(name) = &ask.name else {
        return Ok(added);
    };
    // 허용이 된 뒤에 이름을 붙인다(`nexa-link alias` — 창은 이름 파일을 만지지 않는다). 이름만 안 됐으면
    // 기기는 더해졌다는 것과 그 까닭을 함께 알린다.
    let named = platform::background_command(program)
        .args(adddev::alias_args(home, name, &ask.peer))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output();
    match named {
        Ok(out) if out.status.success() => Ok(adddev::named_remark(
            &added,
            name,
            &String::from_utf8_lossy(&out.stdout),
        )),
        Ok(out) => Err(adddev::unnamed_remark(
            &added,
            name,
            &last_line(&String::from_utf8_lossy(&out.stderr))
                .unwrap_or_else(|| out.status.to_string()),
        )),
        Err(e) => Err(adddev::unnamed_remark(&added, name, &e.to_string())),
    }
}

/// 허용 목록에 기기를 더한다 — 명령줄 `nexa-link allow <기기> <서비스들>`과 같은 일이다(DR-18 · 창은 허용 목록
/// 파일을 만지지 않는다). 이름과 ID 앞부분은 그 명령이 전체 ID로 푼다(DR-35). 에이전트가 떠 있으면 그 명령이
/// 제어 통로로 알려 곧바로 반영되고, 꺼져 있으면 파일에 적힌다.
pub(crate) fn add_device(home: &Path, ask: &adddev::Ask) -> Result<String, String> {
    add_device_with(&agent_program(), home, ask)
}

fn set_relay_with(program: &Path, home: &Path, pick: &RelayPick) -> Result<(), String> {
    relay_sets(pick)
        .iter()
        .try_for_each(|pair| config_set_with(program, home, pair))
}

/// 릴레이를 고른다 — `nexa-link config --set`과 같은 일(DR-18 · 창은 `settings.conf`를 직접 만지지 않는다).
/// 돌려주는 것 = 알릴 것: 공용을 켰을 때 누구에게 무엇이 가는가 · 떠 있는 에이전트는 다시 띄워야 적용된다는 것.
pub(crate) fn set_relay(home: &Path, pick: &RelayPick) -> Result<String, String> {
    set_relay_with(&agent_program(), home, pick)?;
    let status = nlink_core::control::Request::Status.encode();
    let running = platform::control_ask(home, &status).is_ok();
    Ok(relay_remark(pick, running))
}

/// 릴레이를 고른 뒤 알릴 글(순수).
fn relay_remark(pick: &RelayPick, running: bool) -> String {
    let mut parts = vec![t(match pick {
        RelayPick::Public => Msg::RelayOn,
        RelayPick::None => Msg::RelayOff,
        RelayPick::Own(_) => Msg::RelaySaved,
    })];
    if running {
        parts.push(t(Msg::RelayRestart));
    }
    parts.join(" ")
}

/// 로그인 항목이 띄울 명령(순수): (프로그램, 인자). `direct` = 에이전트를 로그인 항목에 바로 적는가 —
/// Windows에서는 아니다(콘솔 프로그램이라 까만 창이 떠 있게 된다 — 창 프로그램이 `--start-agent`로 띄운다).
fn login_command(
    item: nlink_plat::login::Item,
    home: &str,
    system: bool,
    direct: bool,
) -> Vec<String> {
    use nlink_plat::login::Item;
    let folder = if system {
        vec!["--system".to_owned()]
    } else {
        vec!["--home".to_owned(), home.to_owned()]
    };
    let lead: &[&str] = match item {
        // 창은 숨긴 채(트레이 아이콘만) 뜬다.
        Item::Window => &["--hidden"],
        Item::Agent if direct => &[],
        Item::Agent => &["--start-agent"],
    };
    lead.iter().map(|s| (*s).to_owned()).chain(folder).collect()
}

/// 로그인 항목의 지금 상태: (에이전트 — 설치된 서비스를 보는 창에서는 `None`, 창).
pub(crate) fn logins() -> (Option<bool>, bool) {
    use nlink_plat::login::{is_registered, Item};
    let system = WATCHING_SYSTEM.load(std::sync::atomic::Ordering::Relaxed);
    (
        (!system).then(|| is_registered(Item::Agent)),
        is_registered(Item::Window),
    )
}

/// 로그인 항목 가운데 하나라도 이제 없는 프로그램을 가리키는가(포터블 폴더를 옮겼다 — 설정 화면이 알린다).
pub(crate) fn login_lost() -> bool {
    use nlink_plat::login::{lost_program, Item};
    let system = WATCHING_SYSTEM.load(std::sync::atomic::Ordering::Relaxed);
    (!system && lost_program(Item::Agent).is_some()) || lost_program(Item::Window).is_some()
}

/// 로그인 항목에 적을 것: (프로그램, 인자, 그 프로그램을 그대로 적는가 — Windows의 에이전트는 아니다).
fn login_plan(
    item: nlink_plat::login::Item,
    home: &Path,
) -> Result<(PathBuf, Vec<String>, bool), String> {
    use nlink_plat::login::Item;
    let system = WATCHING_SYSTEM.load(std::sync::atomic::Ordering::Relaxed);
    if item == Item::Agent && system {
        return Err(t(Msg::StartIsService).to_owned());
    }
    // 로그인 때는 어느 폴더에서 뜰지 모른다 — 절대 경로로 적는다.
    let home = std::path::absolute(home).map_err(|e| e.to_string())?;
    let home = home.to_str().ok_or("the settings folder is not UTF-8")?;
    let window = platform::program_path().map_err(|e| e.to_string())?;
    let direct = !cfg!(windows);
    let args = login_command(item, home, system, direct);
    match item {
        Item::Window => Ok((window, args, true)),
        Item::Agent => {
            let agent = agent_program();
            if !agent.is_absolute() {
                // PATH에서 찾는 이름뿐이다 — 로그인 항목에는 정해진 자리만 적는다.
                return Err(t(Msg::LoginNoAgent).to_owned());
            }
            Ok(if direct {
                (agent, args, true)
            } else {
                (window, args, false)
            })
        }
    }
}

/// 로그인 항목을 켜거나 끈다(설정 화면의 스위치 — 에이전트 쪽은 `nexa-link autostart --enable`과 같은 일).
/// 돌려주는 것 = 알릴 것(실패는 아니다): 이 창이 적을 것과 **다른 정의**를 덮었거나 지웠다 — 그 자리는
/// 명령줄(`autostart --enable --relay …`)이나 손으로 둔 정의의 자리와 같아서, 거기 적혀 있던 옵션이 사라진다.
pub(crate) fn set_login(
    item: nlink_plat::login::Item,
    on: bool,
    home: &Path,
) -> Result<Option<String>, String> {
    use nlink_plat::login;
    if !on {
        // 지우기 전에 견준다(무엇을 적었을지 알 수 없으면 견주지 않고 지운다 — 끄는 것은 막지 않는다).
        let other = login_plan(item, home)
            .ok()
            .and_then(|(program, args, _)| login::differs(item, &program, &args));
        login::unregister(item).map_err(|e| e.to_string())?;
        return Ok(other.map(|at| tf(Msg::LoginRemovedOther, &[&at.display()])));
    }
    let (program, args, direct) = login_plan(item, home)?;
    let replaced = if direct {
        login::register(item, &program, &args)
    } else {
        login::register_command(item, &program, &args).map(|()| None)
    }
    .map_err(|e| e.to_string())?;
    Ok(replaced.map(|at| tf(Msg::LoginReplaced, &[&at.display()])))
}

/// 덤프의 `nth`번째 버튼이 하는 일을 한다(창 없이 — 확인 단계도 없다).
fn press(home: &Path, nth: usize) -> Result<String, String> {
    let model = load(home);
    let action = model
        .rows()
        .into_iter()
        .filter_map(|row| row.action)
        .nth(nth - 1)
        .ok_or_else(|| format!("there is no button {nth} (see --dump)"))?;
    let who = action.who(&model.names);
    act(home, &action, who.as_deref()).map(|what| format!("{}: {what}", action.label()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if args.iter().any(|a| matches!(*a, "--help" | "-h")) {
        say_text(&usage());
        return ExitCode::SUCCESS;
    }
    let args = match parse(&args) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("nexa-link-ui: {e}\n{}", usage());
            return ExitCode::from(2);
        }
    };
    let home = match home_dir(&args) {
        Ok(home) => home,
        Err(e) => {
            eprintln!("nexa-link-ui: {e}");
            return ExitCode::from(1);
        }
    };
    WATCHING_SYSTEM.store(args.system, std::sync::atomic::Ordering::Relaxed);
    if args.dump {
        say_text(&load(&home).dump());
        return ExitCode::SUCCESS;
    }
    if let Some((key, value)) = &args.set {
        return match set_pref(prefs_path(&args, &home).as_deref(), key, value) {
            Ok(path) => {
                say!("saved {key}={value} ({})", path.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("nexa-link-ui: {e}");
                ExitCode::from(1)
            }
        };
    }
    if let Some(file) = &args.export {
        return done(export_prefs(prefs_path(&args, &home).as_deref(), file));
    }
    if let Some(file) = &args.import {
        return done(import_prefs(prefs_path(&args, &home).as_deref(), file));
    }
    if args.start_agent {
        // 로그인 항목이 부른다(Windows — 콘솔 창 없이 띄우려고 창 프로그램을 거친다). 이미 떠 있으면 그대로 둔다.
        let status = nlink_core::control::Request::Status.encode();
        if platform::control_ask(&home, &status).is_ok() {
            return ExitCode::SUCCESS;
        }
        return match spawn_agent(&home) {
            Ok(what) => {
                say!("{what}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("nexa-link-ui: {e}");
                leave_note(
                    &home.join(ERROR_NOTE),
                    "nexa-link-ui --start-agent",
                    &e,
                    cfg!(windows),
                );
                ExitCode::from(1)
            }
        };
    }
    if let Some(nth) = args.press {
        return match press(&home, nth) {
            Ok(what) => {
                say!("{what}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("nexa-link-ui: {e}");
                ExitCode::from(1)
            }
        };
    }
    // 창은 설정 폴더마다 하나만 띄운다 — 숨은 창(트레이)을 두고 또 켜면 아이콘이 둘이 된다.
    let _seat = match take_seat(&home) {
        Seat::Taken => {
            eprintln!("nexa-link-ui: {ALREADY_OPEN}");
            leave_note(
                &home.join(ERROR_NOTE),
                "nexa-link-ui",
                ALREADY_OPEN,
                cfg!(windows),
            );
            return ExitCode::SUCCESS;
        }
        Seat::Mine(file) => Some(file),
        // 폴더가 아직 없거나 쓸 수 없다 — 막지 않고 띄운다(창은 보여 주기만 한다).
        Seat::Unknown => None,
    };
    let note = home.join(ERROR_NOTE);
    let prefs_at = prefs_path(&args, &home);
    let prefs = prefs_at
        .as_deref()
        .map(prefs::Prefs::load)
        .unwrap_or_default();
    match window::run(
        home,
        prefs,
        prefs_at,
        window::Trial {
            frames: args.frames,
            hold: std::time::Duration::from_secs(args.hold_secs),
            settings: args.settings,
            then_hide: args.then_hide,
        },
        !args.no_tray,
        args.hidden,
    ) {
        Ok(()) => {
            // 지난번의 실패 쪽지는 이제 맞지 않는다.
            let _ = std::fs::remove_file(&note);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("nexa-link-ui: {e}");
            leave_note(&note, COULD_NOT_OPEN, &e, cfg!(windows));
            ExitCode::from(1)
        }
    }
}

const ALREADY_OPEN: &str =
    "the window is already open for this settings folder; look for its tray icon";

/// 이 설정 폴더의 창 자리.
#[derive(Debug)]
enum Seat {
    /// 내가 잡았다 — 이것을 쥐고 있는 동안 내 자리다.
    Mine(platform::WindowLock),
    /// 다른 창이 잡고 있다.
    Taken,
    /// 알 수 없다(폴더가 없다 · 쓸 수 없다 · 잠금 파일 자리에 다른 것이 있다 · 잠금을 지원하지 않는다).
    Unknown,
}

/// 잠금 파일은 `nlink-plat`이 연다 — 연결 파일을 따라가지 않고 본인만 열 수 있게(에이전트 잠금과 같은 방어).
fn take_seat(home: &Path) -> Seat {
    match platform::window_lock(home) {
        Ok(Some(lock)) => Seat::Mine(lock),
        Ok(None) => Seat::Taken,
        Err(_) => Seat::Unknown,
    }
}

/// 창을 띄우지 못한 까닭을 적어 두는 파일(설정 폴더 안 · 한 개 · 덮어쓴다).
const ERROR_NOTE: &str = "nexa-link-ui-error.txt";

/// 창을 띄우지 못한 까닭을 파일로 남긴다(`enabled`일 때만 — Windows).
///
/// Windows의 창 프로그램은 콘솔이 없어 표준 오류에 찍은 글이 버려진다 — 사용자는 "눌러도 안 뜬다"로만 겪는다.
/// 다른 OS는 터미널이나 시스템 기록에 남으므로 파일을 만들지 않는다. 폴더가 없거나 쓸 수 없으면 조용히
/// 넘어간다(폴더를 새로 만들지 않는다).
fn leave_note(path: &Path, lead: &str, why: &str, enabled: bool) {
    if enabled {
        let _ = std::fs::write(path, format!("{lead}: {why}\n"));
    }
}

const COULD_NOT_OPEN: &str = "nexa-link-ui could not open its window";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relay_choice_is_read_from_what_config_prints() {
        let state = |on, own: &str| {
            Some(RelayState {
                on,
                own: own.to_owned(),
            })
        };
        let text = "# settings file: x\n_schema=1\n# on = find peers (off | on)\nnet.public_relay=on\nnet.relay=\nnet.relay_quic_port=7842\n";
        assert_eq!(relay_state_in(text), state(true, ""));
        assert_eq!(
            relay_state_in("net.relay=https://relay.example\nnet.public_relay=off\n"),
            state(false, "https://relay.example")
        );
        // 그 줄이 없거나(옛 판) 모르는 값이면 알 수 없다. 주석 줄은 값이 아니다.
        assert_eq!(relay_state_in("net.relay=\n"), None);
        assert_eq!(relay_state_in("net.public_relay=maybe\n"), None);
        assert_eq!(
            relay_state_in("# net.public_relay=on: peers are found through x\n"),
            None
        );
    }

    #[test]
    fn a_relay_pick_becomes_the_pairs_config_set_takes() {
        assert_eq!(
            relay_sets(&RelayPick::Public),
            ["net.relay=", "net.public_relay=on"]
        );
        assert_eq!(
            relay_sets(&RelayPick::None),
            ["net.public_relay=off", "net.relay="]
        );
        assert_eq!(
            relay_sets(&RelayPick::Own("https://relay.example".to_owned())),
            ["net.relay=https://relay.example"]
        );
        // 비밀(`net.relay_token`)은 어느 길로도 보내지 않는다.
        for pick in [
            RelayPick::Public,
            RelayPick::None,
            RelayPick::Own("x".to_owned()),
        ] {
            assert!(relay_sets(&pick).iter().all(|p| !p.contains("token")));
        }
    }

    /// 기기 더하기가 실제 `nexa-link`까지 이어진다: `allow` → `alias`(격리 폴더 · 지어낸 기기 ID).
    /// 에이전트는 띄우지 않는다 — 꺼진 상태에서 파일에 적히는 길만 본다. 떠 있는 에이전트에 곧바로 반영되는 것
    /// (제어 통로)은 이 시험의 범위 밖이다.
    #[test]
    #[ignore = "needs NLINK_BIN (scripts/gate.sh runs it)"]
    fn adding_a_device_runs_allow_and_then_alias_through_the_real_program() {
        use nlink_core::alias::PeerRef;
        use nlink_core::id::PeerId;
        use nlink_core::service::Service;
        let bin = std::env::var("NLINK_BIN").expect("set NLINK_BIN to the nexa-link program");
        let bin = Path::new(&bin);
        let home = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/ui/tmp")
            .join(format!("nlink-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("home");
        let said = |command: &str| {
            let out = platform::background_command(bin)
                .arg(command)
                .arg("--home")
                .arg(&home)
                .stdout(std::process::Stdio::piped())
                .output()
                .expect("run");
            assert!(out.status.success(), "{command}: {out:?}");
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
        };
        let (first, second) = (PeerId::from_bytes([7; 32]), PeerId::from_bytes([3; 32]));
        let short = |id: &PeerId| model::short_id(&id.to_string()).to_owned();
        let ask = |peer: PeerRef| adddev::Ask {
            peer,
            services: vec![Service::Rdp, Service::Ssh],
            name: Some("office".to_owned()),
        };
        // ① 허용하고 이름을 붙인다 — 알림은 둘 다 됐다고 말한다.
        assert_eq!(
            add_device_with(bin, &home, &ask(PeerRef::Id(first))),
            Ok(format!(
                "allowed rdp,ssh for {}, named office",
                short(&first)
            ))
        );
        // ② 같은 프로그램이 보는 허용 목록과 이름에 그대로 있다.
        let allowed = said("allowed");
        assert!(
            allowed
                .lines()
                .any(|l| l.contains(&first.to_string()) && l.contains("rdp,ssh")),
            "{allowed}"
        );
        let names = said("aliases");
        assert!(
            names
                .lines()
                .any(|l| l.contains("office") && l.contains(&first.to_string())),
            "{names}"
        );
        // ③ 같은 것을 다시 더하면 바뀐 것이 없다고 말한다(이름은 그대로 그 기기의 것).
        assert_eq!(
            add_device_with(bin, &home, &ask(PeerRef::Id(first))),
            Ok(format!(
                "{} was already allowed (nothing changed), named office",
                short(&first)
            ))
        );
        // ④ 다른 기기에 같은 이름을 주면 이름이 옮겨 가고, 어느 기기에 있었는지 알린다.
        assert_eq!(
            add_device_with(bin, &home, &ask(PeerRef::Id(second))),
            Ok(format!(
                "allowed rdp,ssh for {}, named office (the name was on {})",
                short(&second),
                short(&first)
            ))
        );
        // 이름 줄은 이제 둘째 기기를 가리킨다(첫 기기는 이름 없는 아는 기기로만 남는다).
        let names = said("aliases");
        let named: Vec<&str> = names.lines().filter(|l| l.contains("office")).collect();
        assert_eq!(named.len(), 1, "{names}");
        assert!(
            named[0].contains(&second.to_string()) && !named[0].contains(&first.to_string()),
            "{names}"
        );
        // ⑤ 이 PC가 모르는 이름을 기기로 주면 되지 않고, 허용 목록은 그대로다.
        let before = said("allowed");
        let why = add_device_with(bin, &home, &ask(PeerRef::Word("nobody".to_owned())))
            .expect_err("an unknown name");
        assert!(
            why.starts_with("not added: ") && why.contains("nobody"),
            "{why}"
        );
        assert_eq!(said("allowed"), before);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// 실제 `nexa-link`로 릴레이를 읽고 고른다(격리 폴더 · 망을 쓰지 않는다 — 설정 파일만 고친다).
    #[test]
    #[ignore = "needs NLINK_BIN (scripts/gate.sh runs it)"]
    fn the_relay_choice_reads_and_writes_through_the_real_program() {
        let bin = std::env::var("NLINK_BIN").expect("set NLINK_BIN to the nexa-link program");
        let bin = Path::new(&bin);
        let home = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/ui/tmp")
            .join(format!("relay-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("home");
        let state = |on, own: &str| {
            Some(RelayState {
                on,
                own: own.to_owned(),
            })
        };
        assert_eq!(relay_state_with(bin, &home), state(false, ""));
        set_relay_with(bin, &home, &RelayPick::Public).expect("public");
        assert_eq!(relay_state_with(bin, &home), state(true, ""));
        // 직접 넣은 주소: 스위치는 그대로 두고 `net.relay`만 적는다.
        let own = RelayPick::Own("https://relay.example".to_owned());
        set_relay_with(bin, &home, &own).expect("own");
        assert_eq!(
            relay_state_with(bin, &home),
            state(true, "https://relay.example")
        );
        // 공용으로 돌아가면 직접 정한 것이 비워진다 · 없음이면 둘 다 꺼진다.
        set_relay_with(bin, &home, &RelayPick::Public).expect("public again");
        assert_eq!(relay_state_with(bin, &home), state(true, ""));
        set_relay_with(bin, &home, &RelayPick::None).expect("none");
        assert_eq!(relay_state_with(bin, &home), state(false, ""));
        // 틀린 주소는 터널이 거절하고 설정은 그대로다.
        let why = set_relay_with(bin, &home, &RelayPick::Own("not a url".to_owned()))
            .expect_err("bad url");
        assert!(why.contains("net.relay"), "{why}");
        assert_eq!(relay_state_with(bin, &home), state(false, ""));
        // 틀린 설정 파일: 상태를 알 수 없고(콤보를 잠근다) 바꾸려 하면 까닭이 돌아온다.
        std::fs::write(home.join("settings.conf"), "net.bind=not-an-address\n").expect("bad");
        assert_eq!(relay_state_with(bin, &home), None);
        let why = set_relay_with(bin, &home, &RelayPick::Public).expect_err("bad file");
        assert!(why.contains("net.bind"), "{why}");
        // 없는 프로그램.
        let nowhere = Path::new("/nonexistent/nexa-link");
        assert_eq!(relay_state_with(nowhere, &home), None);
        assert!(set_relay_with(nowhere, &home, &RelayPick::None).is_err());
        std::fs::remove_dir_all(&home).expect("clean up");
    }

    #[test]
    fn the_remark_after_a_relay_pick_says_what_follows() {
        // 공용을 켰다: 누구에게 무엇이 가는지를 늘 말한다.
        let on = relay_remark(&RelayPick::Public, false);
        assert!(
            on.starts_with("On. ") && on.contains("ID and IP address"),
            "{on}"
        );
        assert!(!on.contains("again"), "{on}");
        // 에이전트가 떠 있으면 다시 띄우라고 한다.
        assert!(relay_remark(&RelayPick::Public, true).ends_with("start it again to apply."));
        assert_eq!(
            relay_remark(&RelayPick::None, true),
            "Off. Stop the agent and start it again to apply."
        );
        assert_eq!(relay_remark(&RelayPick::None, false), "Off.");
        assert_eq!(
            relay_remark(&RelayPick::Own("https://relay.example".to_owned()), false),
            "Saved."
        );
    }

    #[test]
    fn the_help_lists_the_keys_set_takes_from_the_registry() {
        let help = usage();
        assert!(!help.contains("{SET_KEYS}"));
        for key in ["ui.theme", "ui.lang", "ui.confirm_ms", "ui.dock_icon"] {
            assert!(help.contains(key), "{key}");
        }
        assert!(help.contains("a number from 1000 to 30000 (default 3000)"));
    }

    /// 기기 더하기는 `nexa-link allow`를 돌린다 — 프로그램을 띄우지 못하면 그 까닭을 돌려준다(없는 경로로 본다 ·
    /// 실제 프로그램 · 실제 설정 폴더는 건드리지 않는다).
    #[test]
    fn adding_a_device_reports_a_program_that_cannot_be_run() {
        let ask = adddev::Ask {
            peer: nlink_core::alias::PeerRef::Word("office".into()),
            services: vec![nlink_core::service::Service::Rdp],
            name: Some("office".into()),
        };
        let missing = Path::new("/nonexistent/nlink-no-such-program");
        let why = add_device_with(missing, Path::new("/nonexistent/nlink-home"), &ask)
            .expect_err("nothing to run");
        assert!(why.contains("nlink-no-such-program"), "{why}");
        // 창의 소스에는 허용 목록 파일을 직접 쓰는 길이 없다(DR-18 — 명령줄을 거친다).
        for (name, src) in [
            ("adddev.rs", include_str!("adddev.rs")),
            ("window.rs", include_str!("window.rs")),
        ] {
            let code = src.split("#[cfg(test)]").next().unwrap_or_default();
            assert!(
                !code.contains("save_acl")
                    && !code.contains("allowed.conf")
                    && !code.contains("save_aliases")
                    && !code.contains("aliases.conf"),
                "{name}"
            );
        }
    }

    /// 창은 자식 프로세스를 직접 띄우지 않는다 — `nlink_plat::platform::background_command`로만
    /// (docs/15 §2-7 · Windows에서 까만 창이 뜨지 않게). 이 크레이트의 소스에 자식을 직접 만드는 호출이 생기면 실패한다.
    #[test]
    fn child_processes_start_only_through_the_funnel() {
        let needle = concat!("Command", "::new");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(&src).expect("src") {
            let path = entry.expect("entry").path();
            let text = std::fs::read_to_string(&path).expect("read");
            assert!(
                !text.contains(needle),
                "{}: start child processes with platform::background_command",
                path.display()
            );
        }
    }

    #[test]
    fn the_window_settings_sit_in_the_folder_it_watches_unless_that_is_the_shared_one() {
        let mine = parse(&["--home", "x"]).expect("args");
        assert_eq!(
            prefs_path(&mine, Path::new("x")),
            Some(Path::new("x").join(prefs::FILE))
        );
        let shared = parse(&["--system"]).expect("args");
        let path = prefs_path(&shared, Path::new("shared"));
        assert!(path.is_none_or(|p| !p.starts_with("shared")));
    }

    #[test]
    fn a_setting_is_changed_without_a_window_and_a_bad_one_is_refused() {
        let dir = std::env::temp_dir().join(format!("nlink-ui-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(prefs::FILE);
        let args = parse(&["--set", "ui.theme=light", "--home", "x"]).expect("args");
        assert_eq!(args.set, Some(("ui.theme".to_owned(), "light".to_owned())));
        set_pref(Some(&path), "ui.theme", "light").expect("saved");
        set_pref(Some(&path), "ui.confirm_ms", "5000").expect("saved");
        let saved = prefs::Prefs::load(&path);
        assert_eq!(saved.theme, prefs::ThemeMode::Light);
        assert_eq!(saved.confirm_ms, 5000);
        // 틀린 값 · 모르는 키는 저장하지 않는다.
        assert!(set_pref(Some(&path), "ui.confirm_ms", "5").is_err());
        assert!(set_pref(Some(&path), "ui.nope", "1").is_err());
        assert!(set_pref(None, "ui.theme", "dark").is_err());
        assert_eq!(prefs::Prefs::load(&path), saved);
        assert!(parse(&["--set", "ui.theme"]).is_err());
        // 내보내기 · 가져오기는 파일 하나를 받고, 다른 일과 함께 쓰지 못한다.
        assert_eq!(
            parse(&["--export", "-"]).map(|a| a.export),
            Ok(Some("-".to_owned()))
        );
        assert_eq!(
            parse(&["--import", "x.json", "--home", "h"]).map(|a| a.import),
            Ok(Some("x.json".to_owned()))
        );
        assert!(parse(&["--export"]).is_err() && parse(&["--import"]).is_err());
        assert!(parse(&["--export", "a", "--import", "b"]).is_err());
        assert!(parse(&["--import", "a", "--dump"]).is_err());
        assert!(parse(&["--set", "a=b", "--dump"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_window_per_settings_folder() {
        let dir = std::env::temp_dir().join(format!("nlink-ui-seat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let first = take_seat(&dir);
        assert!(matches!(first, Seat::Mine(_)), "{first:?}");
        assert!(matches!(take_seat(&dir), Seat::Taken));
        // 먼저 뜬 창이 끝나면 자리가 난다(파일은 남아도 된다).
        drop(first);
        assert!(matches!(take_seat(&dir), Seat::Mine(_)));
        // 폴더가 없으면 막지 않는다(만들지도 않는다).
        assert!(matches!(take_seat(&dir.join("missing")), Seat::Unknown));
        assert!(!dir.join("missing").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_reason_shown_is_the_last_line_without_the_program_name() {
        assert_eq!(
            last_line("warning: x\nnexa-link: settings.conf: line 1: bad value\n\n"),
            Some("settings.conf: line 1: bad value".to_owned())
        );
        assert_eq!(last_line("plain"), Some("plain".to_owned()));
        assert_eq!(last_line(" \n\n"), None);
        assert_eq!(last_line(&"x".repeat(1000)).map(|l| l.len()), Some(300));
    }

    #[test]
    fn a_login_item_names_the_folder_and_how_the_program_starts() {
        use nlink_plat::login::Item;
        let words = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        // 창은 숨긴 채 뜬다 — 보던 폴더(또는 설치된 서비스)를 그대로 본다.
        assert_eq!(
            login_command(Item::Window, "/h", false, true),
            words(&["--hidden", "--home", "/h"])
        );
        assert_eq!(
            login_command(Item::Window, "/h", true, true),
            words(&["--hidden", "--system"])
        );
        // 에이전트: 바로 적으면 `expose` 뒤에 붙을 것만 · Windows는 창 프로그램이 대신 띄운다.
        assert_eq!(
            login_command(Item::Agent, "/h", false, true),
            words(&["--home", "/h"])
        );
        assert_eq!(
            login_command(Item::Agent, "/h", false, false),
            words(&["--start-agent", "--home", "/h"])
        );
    }

    /// 개발 빌드의 창은 스위치를 켜도 등록하지 않는다(이 시험은 실제 로그인 항목을 건드리지 않는다 —
    /// 시험 프로그램이 `target/` 아래에 있어서 거절된다).
    #[test]
    fn a_development_build_does_not_register_itself() {
        let refused = set_login(nlink_plat::login::Item::Window, true, Path::new("/h"));
        assert!(refused.is_err_and(|why| why.contains("development build")));
    }

    #[test]
    fn arguments_are_read_and_conflicts_refused() {
        assert_eq!(parse(&[]), Ok(Args::default()));
        assert_eq!(
            parse(&["--dump", "--home", "/x"]),
            Ok(Args {
                dump: true,
                press: None,
                frames: None,
                hold_secs: 0,
                then_hide: false,
                settings: false,
                home: Some("/x".to_owned()),
                system: false,
                no_tray: false,
                hidden: false,
                start_agent: false,
                set: None,
                export: None,
                import: None,
            })
        );
        assert!(parse(&["--hidden"]).is_ok_and(|a| a.hidden));
        assert!(parse(&["--start-agent", "--home", "/x"]).is_ok_and(|a| a.start_agent));
        assert!(parse(&["--start-agent", "--system"]).is_err());
        assert!(parse(&["--start-agent", "--dump"]).is_err());
        assert!(parse(&["--set", "ui.theme=dark", "--set", "ui.lang=ko"]).is_err());
        assert!(parse(&["--home"]).is_err());
        assert!(parse(&["--home", "/x", "--system"]).is_err());
        assert!(parse(&["--nope"]).is_err());
        assert_eq!(parse(&["--no-tray"]).map(|a| a.no_tray), Ok(true));
        assert_eq!(parse(&[]).map(|a| a.no_tray), Ok(false));
        assert_eq!(parse(&["--press", "2"]).map(|a| a.press), Ok(Some(2)));
        assert!(parse(&["--press"]).is_err());
        assert!(parse(&["--press", "0"]).is_err());
        assert!(parse(&["--press", "x"]).is_err());
        assert!(parse(&["--press", "1", "--dump"]).is_err());
        assert_eq!(parse(&["--frames", "3"]).map(|a| a.frames), Ok(Some(3)));
        assert!(parse(&["--frames"]).is_err());
        assert!(parse(&["--frames", "0"]).is_err());
        assert!(parse(&["--frames", "2", "--dump"]).is_err());
        assert!(parse(&["--frames", "2", "--press", "1"]).is_err());
        assert_eq!(
            parse(&["--frames", "2", "--hold-secs", "5"]).map(|a| a.hold_secs),
            Ok(5)
        );
        assert!(parse(&["--hold-secs", "5"]).is_err());
        assert!(parse(&["--frames", "2", "--hold-secs", "301"]).is_err());
        assert_eq!(
            parse(&["--frames", "2", "--settings"]).map(|a| a.settings),
            Ok(true)
        );
        assert!(parse(&["--settings"]).is_err());
        assert_eq!(
            parse(&["--frames", "2", "--then-hide"]).map(|a| a.then_hide),
            Ok(true)
        );
        assert!(parse(&["--then-hide"]).is_err());
        // 설정은 따로 뜨는 창이 됐다 — 창 높이를 정하던 시험용 인자는 없어졌다.
        assert!(parse(&["--frames", "2", "--settings", "--height", "300"]).is_err());
        assert!(parse(&["--frames", "2", "--hold-secs"]).is_err());
    }

    /// 실패 쪽지는 켠 OS에서만, 이미 있는 폴더에만 남긴다(폴더를 만들지 않는다).
    #[test]
    fn the_failure_note_is_written_only_where_enabled_and_only_into_an_existing_folder() {
        // 시험 산출물은 target 아래에만 둔다.
        let tmp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui/tmp");
        std::fs::create_dir_all(&tmp).expect("target tmp folder");
        let folder = tmp.join(format!("note-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let note = folder.join(ERROR_NOTE);
        leave_note(&note, COULD_NOT_OPEN, "no font", true);
        assert!(!folder.exists());
        std::fs::create_dir_all(&folder).expect("test folder");
        leave_note(&note, COULD_NOT_OPEN, "no font", false);
        assert!(!note.exists());
        leave_note(&note, COULD_NOT_OPEN, "no font", true);
        assert_eq!(
            std::fs::read_to_string(&note).expect("note"),
            "nexa-link-ui could not open its window: no font\n"
        );
        leave_note(&note, COULD_NOT_OPEN, "no display", true);
        assert!(std::fs::read_to_string(&note)
            .expect("note")
            .ends_with("no display\n"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
