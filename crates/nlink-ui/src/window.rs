//! 창 껍질 — winit 창 + softbuffer 버퍼에 `view::paint`를 올리고, 마우스 입력을 `view::Controls`에 넘긴다.
//! 제어 통로 호출(상태 묻기 · 버튼의 요청)은 기다림이 있어 화면 스레드에서 부르지 않는다 — 따로 도는
//! 스레드가 하고 결과를 이벤트로 넘긴다.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nexa_ctl::controls::button::Button;
use nexa_ctl::controls::{CardTone, Control};
use nexa_ctl::event::InputEvent;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::Theme;
use nexa_ctl::widget::{Invalidations, Widget};
use nexa_gfx::{Font, Surface};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::i18n::{tf, Msg as Text};
use crate::model::{Action, Agent, Model, Row, Tone};
use crate::prefs::ThemeMode;
use crate::settings::{Os, Outcome, Port, RelayPick, SettingsView, Sys};
use crate::view;

/// 상태를 다시 묻는 간격. 창이 떠 있는 동안에만 돈다.
const REFRESH: Duration = Duration::from_secs(2);
/// Linux에서 창이 대는 앱 식별자(Wayland의 app_id · X11의 WM_CLASS) — 로그인 항목 `nexa-link-ui.desktop`의 이름.
#[cfg(target_os = "linux")]
const APP_ID: &str = "nexa-link-ui";

/// 확인을 기다리는 버튼의 게이지를 옮기는 간격.
const GAUGE_TICK: Duration = Duration::from_millis(33);

/// 다른 스레드가 화면 스레드에 넘기는 것.
#[derive(Debug)]
pub(crate) enum Msg {
    /// 새로 물은 상태와, 묻기 시작할 때의 차례(`Epoch`).
    Model(u64, Model),
    /// 버튼이 시킨 일의 결과(버튼 글 · 결과).
    Done(&'static str, Result<String, String>),
    /// 허용 목록에 기기를 더한 결과(알릴 글 · 안 된 까닭) — Add 버튼 옆의 알림으로 보인다.
    Added(Result<String, String>),
    /// 트레이 아이콘에서 온 것(아이콘 누름 · 메뉴).
    Tray(nexa_tray::TrayEvent),
    /// 설정 화면이 시킨 일의 답과, 시킬 때의 차례.
    Pane(u64, PaneAnswer),
    /// OS에 명령으로 물은 밝게/어둡게의 답(`None` = 알 수 없다).
    OsTheme(Option<bool>),
}

/// 설정 화면이 OS에 시키는 일. 화면 스레드에서 하지 않는다 — 로그인 항목 · 시스템 서비스 · 공용 릴레이는 모두
/// 자식 프로세스를 돌려 읽고 쓰므로, 그동안 창이 멈춘다(형제 저장소에서 "응답 없음"으로 겪은 것). 일꾼 스레드
/// 하나가 받은 차례대로 한다(켜고 끄는 일이 서로 앞지르지 않게).
#[derive(Debug)]
enum PaneJob {
    /// 지금 값을 읽기만 한다(설정 화면을 열 때).
    Read,
    /// 로그인 항목을 켜거나 끈다.
    Logins(Vec<(nlink_plat::login::Item, bool)>),
    /// 릴레이를 고른다(공용 · 없음 · 직접 넣은 주소).
    Relay(RelayPick),
}

/// 일꾼의 답: 읽은 값과, 켜고 끈 일이 있었으면 그 결과(글은 화면 스레드가 지금 언어로 만든다).
#[derive(Debug)]
pub(crate) struct PaneAnswer {
    values: Os,
    logins: Vec<(nlink_plat::login::Item, Result<Option<String>, String>)>,
    relay: Option<Result<String, String>>,
}

/// 답에서 카드에 적을 것(켜고 끈 결과)을 고른다 — 어느 카드에 무엇을(`None` = 지운다). 켜고 끈 일이 없었으면
/// 비어 있다(적혀 있던 것을 둔다).
fn pane_notes(answer: &PaneAnswer) -> Vec<(crate::registry::Id, Option<(String, CardTone)>)> {
    use crate::registry::Id;
    use nlink_plat::login::Item;
    let mut out = Vec::new();
    for (item, done) in &answer.logins {
        let id = match item {
            Item::Window => Id::LoginWindow,
            Item::Agent => Id::LoginAgent,
        };
        out.push((
            id,
            match done {
                Ok(None) => None,
                Ok(Some(note)) => Some((note.clone(), CardTone::Info)),
                Err(why) => Some((tf(Text::LoginNotChanged, &[why]), CardTone::Bad)),
            },
        ));
    }
    match &answer.relay {
        None => {}
        Some(Ok(note)) => out.push((Id::Relay, Some((note.clone(), CardTone::Ok)))),
        Some(Err(why)) => out.push((
            Id::Relay,
            Some((tf(Text::RelayNotChanged, &[why]), CardTone::Bad)),
        )),
    }
    out
}

/// 창과 일꾼이 나눠 보는 표시.
#[derive(Clone, Debug, Default)]
struct PaneFlags {
    /// 아직 끝나지 않은 켜고 끄기의 수 — 끝낼 때 이것이 있으면 기다린다(읽기만 남았으면 기다리지 않는다).
    switching: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// 창이 끝나는 중 — 일꾼은 더 읽지 않는다.
    closing: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// 끝낼 때 일꾼이 맡은 일을 마치기를 기다리는 상한 — 스위치를 누른 직후 창을 끝내도 그 변경이 버려지지 않게.
const PANE_DRAIN: Duration = Duration::from_secs(3);

/// 설정 화면의 일꾼 스레드를 띄운다. 보내는 쪽(창)이 사라지면 줄에 남은 일까지 하고 끝나며, 끝났다고 알린다
/// (돌려주는 둘째 것 — 창이 끝날 때 잠깐 기다린다).
fn pane_worker(
    home: PathBuf,
    proxy: EventLoopProxy<Msg>,
    flags: PaneFlags,
) -> (
    std::sync::mpsc::Sender<(u64, PaneJob)>,
    std::sync::mpsc::Receiver<()>,
) {
    let (tx, rx) = std::sync::mpsc::channel::<(u64, PaneJob)>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        use std::sync::atomic::Ordering::SeqCst;
        // 창이 닫힌 뒤에는 답을 받을 곳이 없다 — 그래도 맡은 일(켜고 끄기)은 끝까지 하고, 읽기는 건너뛴다.
        let mut listening = true;
        for (seq, job) in rx {
            let switching = !matches!(job, PaneJob::Read);
            let (mut logins, mut relay) = (Vec::new(), None);
            match job {
                PaneJob::Read => {}
                PaneJob::Logins(items) => {
                    logins = items
                        .into_iter()
                        .map(|(item, on)| (item, crate::set_login(item, on, &home)))
                        .collect();
                }
                PaneJob::Relay(pick) => relay = Some(crate::set_relay(&home, &pick)),
            }
            if switching {
                flags.switching.fetch_sub(1, SeqCst);
            }
            // 끝내는 중이면 읽지 않는다(이벤트 루프는 아직 살아 있어 보내기는 성공한다 — 표시로 가린다).
            if !listening || flags.closing.load(SeqCst) {
                continue;
            }
            let values = Os {
                logins: crate::logins(),
                login_lost: crate::login_lost(),
                service: nlink_plat::service::state(nlink_plat::platform::OS_KIND).ok(),
                relay: crate::relay_state(&home),
            };
            let answer = PaneAnswer {
                values,
                logins,
                relay,
            };
            listening = proxy.send_event(Msg::Pane(seq, answer)).is_ok();
        }
        let _ = done_tx.send(());
    });
    (tx, done_rx)
}

/// 창을 닫으라고 했을 때 할 일 — 트레이 아이콘이 있으면 숨기기만 한다(아이콘으로 다시 연다 · 끝내기는 메뉴에).
/// 아이콘이 없으면 다시 열 길이 없으므로 끝낸다. 시험용으로 스스로 끝나는 창(`--frames`)은 늘 끝낸다.
/// 숨기기를 끈 사람(`ui.close_to_tray=off`)에게는 닫기 = 끝내기다(에이전트는 계속 돈다).
fn close_hides(tray_shown: bool, self_ending: bool, close_to_tray: bool) -> bool {
    tray_shown && !self_ending && close_to_tray
}

/// 설정 파일에서 쓰지 못한 것의 알림 줄 — 첫 번째 까닭에 나머지 수를 붙인다.
fn conf_notice(problems: &[String]) -> Option<Row> {
    let first = problems.first()?;
    let text = match problems.len() - 1 {
        0 => tf(Text::SettingsFileProblem, &[first]),
        more => tf(Text::SettingsFileProblems, &[first, &more]),
    };
    Some(Row::new(Tone::Bad, text))
}

/// 숨긴 채 뜬 창이 아이콘을 기다려 주는 시간 — 지나도 오르지 않았으면 창을 연다.
const HIDDEN_START_GRACE: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
enum HiddenStart {
    /// 아직 기다린다.
    Wait,
    /// 아이콘이 올랐다 — 더 보지 않는다.
    Settled,
    /// 끝내 오르지 않았다 — 창을 연다(창도 아이콘도 없이 "이미 떠 있다"에 막히는 일이 없게).
    Reveal,
}

fn hidden_start_check(waited: Duration, tray_shown: bool) -> HiddenStart {
    match (tray_shown, waited >= HIDDEN_START_GRACE) {
        (true, _) => HiddenStart::Settled,
        (false, false) => HiddenStart::Wait,
        (false, true) => HiddenStart::Reveal,
    }
}

/// 상태를 물은 차례. 버튼이 시킨 일이 끝날 때마다 하나 오른다 — 그 전에 묻기 시작한 답은 일이 반영되기
/// 전의 모습일 수 있으므로 화면에 올리지 않는다(늦게 온 옛 답이 방금 뺀 줄을 잠깐 되살리지 않게).
type Epoch = std::sync::Arc<std::sync::atomic::AtomicU64>;

/// 이 답을 화면에 올려도 되는가 — 지금까지 올린 것보다 앞선 차례에 물은 답은 버린다.
fn fresh(shown: u64, asked: u64) -> bool {
    asked >= shown
}

/// 화면에 올릴 줄 = (있으면) 마지막으로 시킨 일의 결과 + 상태의 줄. 결과를 맨 위에 둔다 — 목록이 창보다
/// 길어도 실패가 아래에 묻히지 않게.
fn compose(model: &Model, notice: Option<&Row>) -> Vec<Row> {
    let mut rows: Vec<Row> = notice.cloned().into_iter().collect();
    rows.extend(model.rows());
    rows
}

/// 쓸 테마: 설정이 정했으면 그것, `System`이면 OS의 것(`os_dark` = 창의 값과 OS에 물은 값을 고른 것 —
/// `ostheme::system_dark` · 모르면 어둡게).
fn theme_for(mode: ThemeMode, os_dark: Option<bool>) -> Theme {
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        // 모를 때의 값은 설정 창의 괄호 글과 한 곳에서 정한다.
        ThemeMode::System => crate::settings::system_is_dark(os_dark),
    };
    if dark {
        Theme::dark()
    } else {
        Theme::light()
    }
}

/// 복사하지 못했을 때의 줄. 복사 도구가 없어서면(Linux에 `wl-copy` · `xclip` · `xsel`이 하나도 없을 때)
/// 전체 ID를 볼 다른 길을 덧붙인다.
fn copy_failure(e: &std::io::Error) -> String {
    let why = tf(Text::CopyFailed, &[&e.to_string()]);
    if e.kind() == std::io::ErrorKind::NotFound {
        format!("{why} {}", crate::i18n::t(Text::CopyNoTool))
    } else {
        why
    }
}

/// 기기 더하기가 끝난 뒤의 맨 위 줄(순수). 안 됐으면 그 까닭을 올리고 기억해 둔다. 됐으면 **앞서 더하기가 남긴
/// 실패 줄만** 거둔다 — 그새 다른 동작의 결과가 올라와 있으면(글이 다르다) 그대로 둔다.
fn notice_after_add(
    notice: Option<Row>,
    add_failed: Option<String>,
    result: &Result<String, String>,
) -> (Option<Row>, Option<String>) {
    match result {
        Err(why) => (Some(Row::new(Tone::Bad, why.clone())), Some(why.clone())),
        Ok(_) => {
            let ours = notice
                .as_ref()
                .zip(add_failed.as_ref())
                .is_some_and(|(row, text)| row.tone == Tone::Bad && row.text == *text);
            (if ours { None } else { notice }, None)
        }
    }
}

/// 시킨 일의 결과를 한 줄로.
fn notice(label: &str, result: Result<String, String>) -> Row {
    match result {
        Ok(what) => Row::new(Tone::Good, tf(Text::LastAction, &[&label, &what])),
        Err(why) => Row::new(Tone::Bad, tf(Text::LastAction, &[&label, &why])),
    }
}

/// 설정 창 — 열려 있는 동안만 있다(닫으면 창과 그릴 면을 버린다).
struct SetWin {
    // 그리는 면을 창보다 먼저 버린다.
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    window: Rc<Window>,
}

struct App {
    window: Option<Rc<Window>>,
    // 필드는 적힌 순서대로 버려진다 — 그리는 면(surface)을 그것이 기대는 ctx보다 먼저 버리려고 앞에 둔다.
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    set_win: Option<SetWin>,
    ctx: Option<softbuffer::Context<Rc<Window>>>,
    font: Font,
    theme: Theme,
    /// 설정의 테마 고르기(`ui.theme`) — `System`이면 OS가 바뀔 때 따라 바꾼다.
    theme_mode: ThemeMode,
    /// OS의 밝게/어둡게 — 창이 OS를 따르는 동안에만 알 수 있다(테마를 정한 창은 정한 값을 돌려준다).
    os_dark: Option<bool>,
    /// 그 값의 두 원천: 창이 알려 준 것(winit) · OS에 직접 물은 것(Windows 레지스트리 · macOS · Linux의 명령).
    win_dark: Option<bool>,
    os_asked: Option<bool>,
    /// 명령으로 묻는 중인가(겹쳐 묻지 않는다) · 다음에 다시 볼 때 · Linux의 dconf 폴더 지켜보기.
    os_asking: bool,
    theme_next: Instant,
    theme_watch: crate::ostheme::Watch,
    /// 창의 설정과 그것을 저장할 자리(없으면 저장하지 못한다) · 설정 화면.
    prefs: crate::prefs::Prefs,
    prefs_at: Option<PathBuf>,
    /// 설정 창의 내용(창이 닫혀 있어도 있다 — 읽어 둔 값과 고른 분류를 간직한다) · 그 창을 여는 버튼(머리띠).
    settings: SettingsView,
    settings_btn: Button,
    /// Settings 버튼을 눌렀다 — 창은 이벤트 루프를 쥔 곳(`about_to_wait`)에서 연다.
    want_settings: bool,
    /// 시험(`--settings`)인가 — 설정 창을 연 채 띄우고 그 창에 그린 것을 센다.
    trial_settings: bool,
    /// 설정 창 안의 마우스 자리 · 눌려 있는 보조 키.
    set_cursor: (i32, i32),
    /// 설정 창의 커서가 지금 좌우 화살표인가(경계 위 · 끄는 중).
    set_resizing: bool,
    /// 설정 창 자리에 띄운 파일 선택기와 그것으로 할 일(내보내기 · 가져오기) — 떠 있는 동안 설정 창의 입력과
    /// 그림은 선택기의 것이다(형제 nexa-clip의 설정 창과 같은 방식 · 창을 따로 만들지 않는다).
    picker: Option<(Box<nexa_dlg::FilePicker>, Port)>,
    /// Edit JSON으로 열어 둔 파일의 감시(형제 nexa-sql과 같다 — 1초마다 고친 시각을 보고, 저장됐으면 들인다).
    /// 설정 창이 열려 있는 동안만 본다.
    json_watch: Option<JsonWatch>,
    mods: winit::keyboard::ModifiersState,
    /// Dock에 보이게 해 둔 상태(macOS · `None` = 아직 정하지 않았다).
    dock_shown: Option<bool>,
    /// 설정 화면의 일꾼에게 일을 보내는 곳 · 마지막으로 보낸 차례 · 마지막으로 받은 값(화면을 다시 만들 때
    /// OS에 또 묻지 않고 이것을 올린다).
    pane_tx: Option<std::sync::mpsc::Sender<(u64, PaneJob)>>,
    /// 일꾼이 끝났다고 알리는 곳 · 일꾼과 나눠 보는 표시.
    pane_done: Option<std::sync::mpsc::Receiver<()>>,
    pane_flags: PaneFlags,
    pane_seq: u64,
    pane_values: Option<Os>,
    /// 설정 화면을 연 채 띄운 시험(`--settings`)인가 — 그러면 일꾼의 첫 답이 온 뒤에 그린 것만 센다.
    await_pane: bool,
    scale: f32,
    home: PathBuf,
    proxy: EventLoopProxy<Msg>,
    /// 상태를 묻는 차례(스레드와 나눠 쓴다) · 화면에 올린 답의 차례.
    epoch: Epoch,
    shown: u64,
    model: Model,
    /// 마지막으로 시킨 일의 결과.
    notice: Option<Row>,
    /// 기기 더하기가 안 돼 맨 위 줄에 남긴 글 — 다음 더하기가 되면 그 줄만 거둔다(`notice_after_add`).
    add_failed: Option<String>,
    /// 지금의 `notice`가 설정 파일(`ui.conf`)에서 쓰지 못한 값의 알림인가 — 저장이 되면 지운다.
    conf_noticed: bool,
    /// 지금 화면에 올라 있는 줄. 새 상태가 와도 이 줄들이 같으면 다시 그리지 않는다.
    rows: Vec<Row>,
    controls: view::Controls,
    /// 마우스 자리(창 안 · 픽셀).
    cursor: (i32, i32),
    scroll: view::Scroll,
    /// 이만큼 그리고 나면 스스로 끝낸다(`--frames` · 시험용). 없으면 닫을 때까지 돈다. 에이전트의 첫 답이
    /// 온 뒤(`loaded`)에 그린 것만 센다 — "asking the agent..."만 그리고 끝나지 않게.
    frames_left: Option<u32>,
    loaded: bool,
    /// 다 그린 뒤 끝내기 전에 창을 띄워 둘 시간(`--hold-secs` · 시험용 — 그동안 화면을 찍는다).
    hold: Duration,
    /// 다 그린 뒤 창을 숨긴다(`--then-hide` · 시험용).
    then_hide: bool,
    /// 창이 숨어 있다 — 그릴 면을 놓았고, 다시 보일 때까지 그리지 않는다.
    veiled: bool,
    /// 띄워 두기가 끝나는 때(다 그린 뒤에 정해진다).
    hold_until: Option<Instant>,
    /// 창을 띄우거나 그릴 면을 얻지 못한 까닭 — 있으면 `run`이 실패로 끝난다(빈 창 · 종료 코드 0으로 남지 않게).
    error: Option<String>,
    /// 트레이 아이콘을 쓸 것인가(`--no-tray`면 아니다) · 떠 있는 아이콘 · 거기 올려 둔 내용.
    want_tray: bool,
    /// 숨긴 채 시작한다(`--hidden` — 로그인할 때 띄운 창).
    start_hidden: bool,
    /// 숨긴 채 뜬 때 — 아이콘이 오르는지 지켜보는 동안만 있다.
    hidden_since: Option<Instant>,
    tray: Option<nexa_tray::TrayHandle>,
    tray_shown: Option<nexa_tray::TrayContent>,
    /// 창 · 작업 표시줄 · Dock에 올려 둔 앱 아이콘(32px 그림으로 견준다) — 상태가 바뀔 때만 다시 올린다.
    icon_shown: Option<Vec<u8>>,
    /// 두 창의 포커스 — 창 투명도가 이것을 따른다(`alpha`).
    alpha: crate::alpha::Focus,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("rows", &self.rows)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// 앱 아이콘의 한 변(픽셀): 제목 막대 · 창 전환기 / Windows 작업 표시줄 / macOS Dock(128pt@2x까지 다시 줄이지 않게).
const ICON_SMALL: u32 = 32;
#[cfg(windows)]
const ICON_TASKBAR: u32 = 64;
const ICON_DOCK: u32 = 256;

impl ApplicationHandler<Msg> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // 로그인할 때 띄운 창(`--hidden`)은 트레이 아이콘만 보인다 — 아이콘을 쓰지 않으면 그대로 연다.
        let win_starts_hidden = self.start_hidden && self.want_tray && self.frames_left.is_none();
        let attrs = Window::default_attributes()
            .with_title(view::TITLE)
            .with_inner_size(winit::dpi::LogicalSize::new(640.0, 560.0))
            // 로그인할 때 띄운 창(`--hidden`)은 트레이 아이콘만 보인다 — 아이콘을 쓰지 않으면 그대로 연다.
            .with_visible(!win_starts_hidden)
            // 밝게/어둡게를 골랐으면 제목 막대도 그렇게(`None` = OS를 따른다).
            .with_theme(match self.theme_mode {
                ThemeMode::System => None,
                ThemeMode::Light => Some(winit::window::Theme::Light),
                ThemeMode::Dark => Some(winit::window::Theme::Dark),
            });
        let win = match open_window(el, attrs) {
            Ok(win) => win,
            Err(why) => return self.fail(el, why),
        };
        self.note_os_theme(win.theme());
        let win = Rc::new(win);
        #[allow(clippy::cast_possible_truncation)]
        {
            self.scale = win.scale_factor() as f32;
        }
        let ctx = match softbuffer::Context::new(win.clone()) {
            Ok(ctx) => ctx,
            Err(e) => return self.fail(el, format!("cannot draw into the window: {e}")),
        };
        self.ctx = Some(ctx);
        self.window = Some(win);
        // 숨긴 채 뜨는 창은 그릴 면을 잡지 않는다(처음 보일 때 잡는다 — `unveil`).
        self.veiled = win_starts_hidden;
        // 창이 값을 주지 않았으면 OS에 묻는다(답은 뒤에 온다) · 보이는 창이면 바뀌는 것도 지켜본다.
        self.follow_os_theme();
        if !self.veiled {
            if let Err(why) = self.take_surface() {
                return self.fail(el, why);
            }
        }
        self.request_redraw();
        self.sync_icon();
        self.tune_alpha();
        self.apply_alpha();
        self.start_tray();
        self.sync_dock();
        // OS가 어두운지 이제 안다 — 고를 것의 괄호("System (Dark)")를 맞춘다.
        self.settings.rebuild(&self.prefs, self.sys());
        if self.trial_settings {
            self.open_settings(el);
        }
        // 숨긴 채 떴는데 아이콘을 올리지 못했으면 연다(다시 열 길이 없는 창이 남지 않게).
        if self.start_hidden {
            if self.tray.is_none() {
                self.reveal();
            } else {
                // 손잡이는 있어도 셸이 아직 받지 않았을 수 있다(Windows — 로그인 직후) — 조금 뒤에 다시 본다.
                self.hidden_since = Some(Instant::now());
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, msg: Msg) {
        // 상태 갱신이 올 때마다(약 2초) 한 번 본다 — 숨긴 채 뜬 창의 아이콘이 끝내 오르지 않았으면 창을 연다.
        if let Some(since) = self.hidden_since {
            let shown = self
                .tray
                .as_ref()
                .is_some_and(nexa_tray::TrayHandle::is_shown);
            match hidden_start_check(since.elapsed(), shown) {
                HiddenStart::Wait => {}
                HiddenStart::Settled => self.hidden_since = None,
                HiddenStart::Reveal => {
                    self.hidden_since = None;
                    self.reveal();
                }
            }
        }
        match msg {
            Msg::Model(asked, _) if !fresh(self.shown, asked) => {}
            Msg::Model(asked, model) => {
                self.shown = asked;
                self.model = model;
                // 설정 창의 릴레이 카드에 지금 떠 있는 에이전트가 쓰는 것을 적는다.
                let live = match &self.model.agent {
                    Agent::Running { status, .. } => {
                        Some(status.relays.iter().map(|r| r.url.clone()).collect())
                    }
                    _ => None,
                };
                if self.settings.set_live_relays(live) {
                    self.redraw_settings();
                }
                // 트레이 아이콘이 뒤늦게 오르거나 사라졌으면 Dock도 따라간다.
                self.sync_dock();
                if !self.loaded {
                    self.loaded = true;
                    self.request_redraw();
                    self.redraw_settings();
                }
            }
            Msg::Tray(ev) => return self.on_tray(el, ev),
            Msg::OsTheme(dark) => {
                self.os_asking = false;
                self.os_asked = dark;
                self.retheme();
            }
            Msg::Pane(seq, answer) => {
                // 켜고 끈 일의 결과는 늘 적는다. 값은 마지막으로 시킨 일의 답만 올린다 — 그 뒤에 사용자가 또
                // 바꿨으면 이 답은 옛 모습이다(뒤따라오는 답이 맞춘다).
                for (id, note) in pane_notes(&answer) {
                    self.settings.set_note(id, note);
                }
                if seq == self.pane_seq {
                    self.pane_values = Some(answer.values.clone());
                    self.settings.set_os(answer.values);
                    self.await_pane = false;
                }
                self.redraw_settings();
                return;
            }
            Msg::Added(result) => {
                self.controls.added(&result);
                // 안 된 까닭은 맨 위 줄에도 남긴다(알림은 몇 초 뒤 사라진다) — 그 뒤 성공하면 그 줄만 거둔다.
                let (notice, failed) =
                    notice_after_add(self.notice.take(), self.add_failed.take(), &result);
                self.notice = notice;
                self.add_failed = failed;
                if result.is_err() {
                    self.conf_noticed = false;
                }
                self.request_redraw();
            }
            Msg::Done(label, result) => {
                self.notice = Some(notice(label, result));
                self.conf_noticed = false;
                // 결과는 맨 위 줄이다 — 굴려 둔 채면 보이지 않으니 처음으로 돌아간다(줄이 앞과 같아도 그린다).
                if self.scroll.skip != 0 {
                    self.scroll = view::Scroll::default();
                    self.request_redraw();
                }
            }
        }
        // 화면에 오를 줄이 같으면 다시 그리지 않는다(유휴에는 아무 일도 하지 않게). 모델째 견주면 켜진 시간이
        // 초 단위로 달라 늘 다르다 — 줄에는 초를 싣지 않는다(`model::duration`).
        // 확인을 기다린 지 오래된 버튼은 물린다(갱신 때마다 본다).
        if self.controls.expire(Instant::now()) {
            self.request_redraw();
        }
        let rows = compose(&self.model, self.notice.as_ref());
        if self.rows != rows {
            self.controls.sync(&rows, Instant::now());
            self.scroll.skip = self.scroll.skip.min(rows.len().saturating_sub(1));
            self.rows = rows;
            self.request_redraw();
        }
        self.sync_tray();
    }

    /// 이벤트 루프가 끝난다 — 어느 길로 끝나든 여기를 지난다(macOS의 ⌘Q · 앱 메뉴 Quit · 로그아웃은 `run_app`
    /// 다음 줄에 닿지 않고 프로세스가 끝난다). 막 누른 스위치의 일이 남아 있으면 일꾼이 마치기를 잠깐 기다린다.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        use std::sync::atomic::Ordering::SeqCst;
        self.pane_flags.closing.store(true, SeqCst);
        // 보내는 쪽을 놓으면 일꾼은 줄을 비우고 끝난다.
        self.pane_tx = None;
        if self.pane_flags.switching.load(SeqCst) == 0 {
            return;
        }
        // 기다리는 동안 멈춘 창이 보이지 않게 숨긴다.
        if let Some(w) = &self.window {
            w.set_visible(false);
        }
        if let Some(done) = self.pane_done.take() {
            let _ = done.recv_timeout(PANE_DRAIN);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // 확인을 기다리는 버튼이 있으면 게이지를 움직이려고 자주 깨어난다 — 없으면 일이 있을 때만.
        let now = Instant::now();
        // 둘 다 옮긴다(`||`로 잇지 않는다 — 한쪽이 바뀌면 다른 쪽 시계가 멈춘다).
        let moved = self.controls.tick(now) | self.settings_btn.tick(view::clock_ms(now));
        if moved {
            self.request_redraw();
        }
        // 설정 창은 열려 있을 때만 움직인다.
        let set_open = self.set_win.is_some();
        if set_open && self.settings.tick(now) {
            self.redraw_settings();
        }
        // 파일 선택기: 폴더를 읽는 동안 · 움직이는 동안 시각을 받는다.
        let mut picking = false;
        if let Some((picker, _)) = &mut self.picker {
            let moved = picker.tick(view::clock_ms(now));
            picking = picker.animating();
            if moved {
                self.redraw_settings();
            }
        }
        if std::mem::take(&mut self.want_settings) {
            self.open_settings(el);
        }
        let json_due = if set_open { self.json_tick(now) } else { None };
        let busy = self.controls.waiting()
            || self.settings_btn.is_animating()
            || (set_open && self.settings.animating(now))
            || picking;
        // 포커스를 잃고 잠깐 기다린 뒤 "포커스 없음" 투명도로 넘어간다.
        if self.alpha.tick(now) {
            self.apply_alpha();
        }
        // 다음에 깨어날 때: 움직이는 것이 있으면 곧 · 아니면 투명도와 JSON 감시 가운데 이른 쪽 · 없으면 일이 올 때.
        let due = [self.alpha.due(), json_due, self.theme_tick(now)]
            .into_iter()
            .flatten()
            .min();
        el.set_control_flow(match (busy, due) {
            (true, _) => ControlFlow::WaitUntil(now + GAUGE_TICK),
            (false, Some(at)) => ControlFlow::WaitUntil(at),
            (false, None) => ControlFlow::Wait,
        });
        self.check_hold(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // 설정 창의 이벤트는 따로 받는다(창이 둘이다 — 어느 창의 것인지 가른다).
        if self.set_win.as_ref().is_some_and(|w| w.window.id() == id) {
            return self.settings_event(el, event);
        }
        if self.window.as_ref().is_none_or(|w| w.id() != id) {
            // 이미 닫은 창에 뒤늦게 온 것.
            return;
        }
        if let WindowEvent::Focused(focused) = event {
            if self.alpha.set_main(focused, Instant::now()) {
                self.apply_alpha();
            }
        }
        match event {
            WindowEvent::CloseRequested => self.close(el),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.scale = scale_factor as f32;
                }
                self.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => self.mods = mods.state(),
            // 기기 칸에 포커스가 있으면 키는 그리로 간다(Esc는 포커스만 놓는다 — 창을 닫지 않는다).
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed && self.controls.add().focused() => {
                self.add_key(&event);
            }
            // 누르고 있어 되풀이되는 키와, 창이 포커스를 얻을 때 OS가 지어내는 누름은 받지 않는다 — Esc를 누르고
            // 있으면 설정 화면을 닫고 이어서 창까지 닫는다(형제 저장소에서 겪은 것).
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed
                && !event.repeat
                && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                // 확인을 기다리는 버튼이 있으면 그것을 물린다 · 없으면 창을 닫는다.
                if self.controls.disarm() {
                    self.request_redraw();
                } else {
                    self.close(el);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.cursor = (position.x as i32, position.y as i32);
                }
                // 버튼이 마우스가 올라온 것을 알게 한다(올라오고 떠날 때만 다시 그린다).
                let (x, y) = self.cursor;
                self.input(&InputEvent::MouseMove { x, y });
            }
            // 창 밖으로 나갔다 — 올라와 있던 버튼의 표시를 지운다.
            WindowEvent::CursorLeft { .. } => self.input(&InputEvent::MouseMove { x: -1, y: -1 }),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = self.cursor;
                self.input(&match state {
                    ElementState::Pressed => InputEvent::MouseDown {
                        x,
                        y,
                        shift: false,
                        primary: false,
                    },
                    ElementState::Released => InputEvent::MouseUp { x, y },
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // 휠 한 칸 = 3줄 · 터치패드(픽셀)는 줄 높이 어림(20 논리 픽셀)으로 나눈다. 위로 굴리면 양수가 온다.
                // 한 줄이 못 되는 값은 `Scroll`이 모아 둔다.
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(-y) * 3.0,
                    MouseScrollDelta::PixelDelta(p) => -p.y / (20.0 * f64::from(self.scale)),
                };
                if self.scroll.wheel(lines) {
                    // 굴리면 버튼의 자리가 바뀐다 — 확인을 기다리던 것은 물린다.
                    self.controls.disarm();
                    self.request_redraw();
                }
            }
            // 창을 떠나면 확인을 물린다(돌아와서 한 번 누른 것이 동작하지 않게).
            WindowEvent::Focused(false) => {
                // 기기 칸의 포커스도 놓는다(보지 않는 창에서 커서가 깜박이느라 깨어나지 않게).
                if self.controls.disarm() | self.controls.add().blur() {
                    self.request_redraw();
                }
            }
            // 크기가 바뀌면 버퍼가 새로 잡힌다 — OS가 다시 그리라고 하지 않는 곳에서도 그린다.
            WindowEvent::ThemeChanged(os) => {
                self.note_os_theme(Some(os));
                // Windows는 이 값보다 레지스트리가 먼저다 — 다시 읽는다.
                self.follow_os_theme();
            }
            WindowEvent::Resized(_) => self.request_redraw(),
            WindowEvent::RedrawRequested => match self.paint() {
                Err(why) if self.frames_left.is_some() => self.fail(el, why),
                // 평소에는 한 장을 못 그려도 다음 장을 기다린다(창을 줄여 넓이가 0인 때 등).
                Err(_) => {}
                // 설정 창을 연 시험은 그 창에 그린 것을 센다.
                Ok(()) if self.trial_settings => {}
                Ok(()) => self.frame_done(),
            },
            _ => {}
        }
    }
}

/// `--then-hide`(시험용)가 숨기기 전에 여닫기를 되풀이하는 횟수.
const HIDE_ROUNDS: u32 = 20;

/// 띄워 두는 동안 이 파일이 홈 폴더에 생기면 바로 끝낸다(시험 스크립트가 화면을 다 찍었다는 신호 —
/// 시간으로 맞추면 찍기 전에 창이 닫힐 수 있다).
const HOLD_DONE_FILE: &str = "ui-hold-done";

impl App {
    /// 띄워 두기(`--hold-secs`)가 끝났는지 본다. 아직이면 잠깐 뒤에 다시 깨어난다.
    fn check_hold(&self, el: &ActiveEventLoop) {
        let Some(until) = self.hold_until else {
            return;
        };
        let now = Instant::now();
        if now >= until || self.home.join(HOLD_DONE_FILE).exists() {
            // 트레이 아이콘이 OS에 올랐는지 적는다(시험 스크립트가 Windows · macOS에서 본다). 끝날 때 본다 —
            // Windows의 셸은 첫 등록을 거절하기도 하고, 그때는 잠시 뒤 다시 넣은 것이 오른다(T-84).
            let shown = self.tray.as_ref().is_some_and(|t| t.is_shown());
            eprintln!("tray {}", if shown { "shown" } else { "not shown" });
            // 설정 창을 연 시험이면 마지막 그림에 무엇이 들어갔는지 적는다(스크립트가 본다).
            if self.trial_settings {
                let (cards, content) = self.settings.drawn();
                eprintln!("settings window drawn ({cards} cards, content {content}px)");
            }
            el.exit();
        } else {
            el.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(200)));
        }
    }

    /// 트레이 아이콘을 띄운다(창이 뜬 뒤 한 번 · 메인 스레드). 못 띄우면 없는 채로 돈다 — 그때 창 닫기는 끝내기다.
    fn start_tray(&mut self) {
        if !self.want_tray || self.tray.is_some() {
            return;
        }
        let content = crate::tray::content(&self.model.agent);
        let proxy = self.proxy.clone();
        self.tray = nexa_tray::spawn(content.clone(), move |ev| {
            let _ = proxy.send_event(Msg::Tray(ev));
        });
        if self.tray.is_some() {
            self.tray_shown = Some(content);
            // 숨긴 창은 Dock 아이콘을 눌러도 되살아난다(macOS · T-92 ④) — 트레이 아이콘을 누른 것과 같은 길.
            // 창을 숨길 수 있는 것은 아이콘이 오른 뒤뿐이라 여기서 건다. 걸지 못해도(다른 OS) 그대로 돈다.
            let proxy = self.proxy.clone();
            let _ = nexa_tray::on_dock_reopen(move || {
                let _ = proxy.send_event(Msg::Tray(nexa_tray::TrayEvent::Activate));
            });
        }
    }

    /// 앱 아이콘을 지금 상태의 그림으로 — 트레이가 없는 곳(Linux · `--no-tray`)에서도 상태가 아이콘에 보인다.
    /// Windows = 제목 막대(32)와 작업 표시줄(64) · Linux X11 = 창 아이콘(Wayland는 `.desktop`의 몫이라 바뀌지
    /// 않는다) · macOS = Dock(`nexa-tray`가 한다 — 묶음 없이 띄운 실행 파일도 제 그림을 갖는다).
    fn sync_icon(&mut self) {
        let Some(win) = &self.window else { return };
        let small = crate::tray::app_icon(&self.model.agent, ICON_SMALL);
        if self.icon_shown.as_ref() == Some(&small) {
            return;
        }
        let icon = |side: u32| {
            winit::window::Icon::from_rgba(
                crate::tray::app_icon(&self.model.agent, side),
                side,
                side,
            )
            .ok()
        };
        if cfg!(target_os = "macos") {
            nexa_tray::set_app_icon(
                &crate::tray::app_icon(&self.model.agent, ICON_DOCK),
                ICON_DOCK,
            );
        } else {
            win.set_window_icon(icon(ICON_SMALL));
            // 열려 있는 설정 창도 같은 그림으로.
            if let Some(set) = &self.set_win {
                set.window.set_window_icon(icon(ICON_SMALL));
            }
            #[cfg(windows)]
            winit::platform::windows::WindowExtWindows::set_taskbar_icon(
                win.as_ref(),
                icon(ICON_TASKBAR),
            );
        }
        self.icon_shown = Some(small);
    }

    /// 상태가 바뀌었으면 앱 아이콘과 트레이의 그림 · 글을 맞춘다(같으면 OS를 부르지 않는다).
    fn sync_tray(&mut self) {
        self.sync_icon();
        let Some(tray) = &self.tray else { return };
        let content = crate::tray::content(&self.model.agent);
        if self.tray_shown.as_ref() != Some(&content) {
            tray.update(content.clone());
            self.tray_shown = Some(content);
        }
    }

    fn on_tray(&mut self, el: &ActiveEventLoop, ev: nexa_tray::TrayEvent) {
        use nexa_tray::TrayEvent::{Activate, Item};
        match ev {
            Activate | Item(crate::tray::OPEN) => self.raise_main(),
            // 설정: 주 창을 먼저 되살리고(숨어 있으면 설정 창이 기댈 창이 없다) 설정 창을 연다 — 이미 떠 있으면
            // 앞으로 가져온다(형제 nexa-beep의 트레이 "설정"과 같은 차례).
            Item(crate::tray::SETTINGS) => {
                self.raise_main();
                self.open_settings(el);
            }
            Item(crate::tray::QUIT) => el.exit(),
            Item(_) => {}
        }
    }

    /// 숨겼거나 줄여 둔 주 창을 다시 보이고 앞으로 가져온다.
    fn raise_main(&mut self) {
        self.unveil();
        if let Some(w) = &self.window {
            w.set_visible(true);
            w.set_minimized(false);
            w.focus_window();
            w.request_redraw();
        }
        // Windows는 창을 다시 보일 때 확장 스타일을 새로 써서 투명도가 빠진다 — 보인 뒤 다시 건다.
        self.apply_alpha();
    }

    /// 그릴 면을 잡는다(창을 만든 직후 · 숨겼던 창을 다시 보일 때).
    fn take_surface(&mut self) -> Result<(), String> {
        let (Some(ctx), Some(win)) = (&self.ctx, &self.window) else {
            return Err("there is no window to draw into".to_owned());
        };
        let surface = softbuffer::Surface::new(ctx, win.clone())
            .map_err(|e| format!("cannot draw into the window: {e}"))?;
        self.surface = Some(surface);
        Ok(())
    }

    /// 창을 숨긴다 — 그릴 면의 픽셀(창 넓이만큼)을 놓는다. 숨어 있는 동안에는 트레이 아이콘만 남는다(DR-17).
    ///
    /// 면 자체는 버리지 않고 1×1로 줄여 한 장 올린다: softbuffer 0.4의 macOS 구현은 면을 만들 때 창에 층을
    /// 붙이고 버릴 때 떼지 않아, 버렸다 다시 만들면 여닫을 때마다 층과 마지막 그림이 쌓인다(한 번에 3~4MB —
    /// 협업 세션 실측). 줄이기는 세 OS에서 같은 코드이고, 다시 그릴 때 `paint`가 창 크기로 되돌린다.
    fn veil(&mut self) {
        if let Some(w) = &self.window {
            w.set_visible(false);
        }
        if let Some(surface) = self.surface.as_mut() {
            let one = NonZeroU32::MIN;
            if surface.resize(one, one).is_ok() {
                if let Ok(buf) = surface.buffer_mut() {
                    let _ = buf.present();
                }
            }
        }
        self.veiled = true;
        // 숨은 동안에는 OS 테마를 지켜보지 않는다(감시 스레드가 깨어나지 않게) — 다시 보일 때 한 번 본다.
        self.theme_watch.set(false);
        // 숨은 창은 그리지 않는다 — 떠 있던 알림을 거둬 숨은 채 깨어나지 않게 한다.
        self.controls.hush();
    }

    /// 숨겼던 창을 다시 그릴 수 있게 한다(보이게 하는 것은 부르는 쪽). 숨겨서 뜬 창은 여기서 처음 면을 잡는다 —
    /// 못 잡으면 다음에 그릴 때 다시 해 본다(`paint`).
    fn unveil(&mut self) {
        if self.veiled {
            self.veiled = false;
            if self.surface.is_none() {
                let _ = self.take_surface();
            }
            // 숨어 있는 동안 OS 테마가 바뀌었을 수 있다 — 한 번 보고, 다시 지켜본다.
            self.follow_os_theme();
        }
    }

    fn reveal(&mut self) {
        self.unveil();
        if let Some(w) = &self.window {
            w.set_visible(true);
            w.request_redraw();
        }
        // Windows는 창을 다시 보일 때 확장 스타일을 새로 써서 투명도가 빠진다 — 보인 뒤 다시 건다.
        self.apply_alpha();
        // 숨겨서 뜬 창은 미리 읽지 않았다 — 처음 보일 때 읽어 둔다(설정 화면의 스위치가 꺼짐으로 잠깐 보이지 않게).
        if self.pane_values.is_none() && self.pane_seq == 0 {
            self.ask_pane(PaneJob::Read);
        }
    }

    /// 창을 닫으라고 했다 — 트레이 아이콘이 있으면 숨기고, 없으면 끝낸다.
    fn close(&mut self, el: &ActiveEventLoop) {
        // 아이콘이 **지금** OS에 올라 있을 때만 숨긴다 — 띄우긴 했어도 셸이 받아 주지 않았으면(Windows) 다시 열
        // 길이 없다.
        let shown = self
            .tray
            .as_ref()
            .is_some_and(nexa_tray::TrayHandle::is_shown);
        if close_hides(shown, self.frames_left.is_some(), self.prefs.close_to_tray) {
            // 확인을 기다리던 버튼은 물린다(다시 열었을 때 한 번 누른 것이 동작하지 않게).
            self.controls.disarm();
            self.veil();
        } else {
            el.exit();
        }
    }

    /// 창을 쓸 수 없게 됐다 — 까닭을 남기고 끝낸다.
    fn fail(&mut self, el: &ActiveEventLoop, why: String) {
        self.error = Some(why);
        el.exit();
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 마우스 입력을 버튼에 넘기고, 확인까지 끝난 동작이 있으면 시킨다.
    fn input(&mut self, ev: &InputEvent) {
        // 머리띠의 Settings 버튼 — 설정 창을 열거나 앞으로 가져온다.
        let mut inv = Invalidations::default();
        self.settings_btn.on_event(ev, &mut inv);
        // 누른 버튼에 포커스 테가 남지 않게.
        self.settings_btn.set_focused(false);
        if self.settings_btn.take_clicked() {
            self.want_settings = true;
            self.controls.disarm();
        }
        if !inv.is_empty() {
            self.request_redraw();
        }
        let (redraw, fire) = self.controls.on_event(ev, Instant::now());
        if redraw {
            self.request_redraw();
        }
        if let Some(copy) = self.controls.take_copy() {
            // 클립보드에 실제로 올라간 뒤에만 체크와 알림을 보인다 — 실패는 결과 줄에 까닭을 적는다.
            // 한계: 복사는 화면 스레드에서 OS의 도구를 띄우고 끝나기를 기다린다(짧지만 그동안 창이 멈춘다 —
            // 일꾼 스레드로 옮기는 것은 아직 하지 않았다).
            match nlink_plat::clipboard::set_text(&copy.text) {
                Ok(()) => self.controls.copied(copy.row, copy.whole, Instant::now()),
                Err(e) => {
                    self.notice = Some(Row::new(Tone::Bad, copy_failure(&e)));
                    self.conf_noticed = false;
                    // 결과는 맨 위 줄이다 — 굴려 둔 채면 보이지 않으니 처음으로 돌아간다(`Msg::Done`과 같다).
                    self.scroll = view::Scroll::default();
                    self.rows = compose(&self.model, self.notice.as_ref());
                    self.controls.sync(&self.rows, Instant::now());
                }
            }
            self.request_redraw();
        }
        if let Some(action) = fire {
            self.start(action);
        }
        // 기기를 더하는 줄의 Add(또는 Enter) — 읽지 못한 글은 보내지 않고 그 자리에서 알린다.
        match self.controls.add().take_ask() {
            Some(Ok(ask)) => self.add_device(ask),
            Some(Err(why)) => {
                self.controls.added(&Err(why));
                self.request_redraw();
            }
            None => {}
        }
    }

    /// 허용 목록에 기기를 더한다 — 따로 도는 스레드에서 `nexa-link allow`를 돌리고(그동안 창이 멈추지 않게),
    /// 결과와 그 뒤의 상태를 화면 스레드로 넘긴다.
    fn add_device(&self, ask: crate::adddev::Ask) {
        let (home, proxy) = (self.home.clone(), self.proxy.clone());
        let epoch = Epoch::clone(&self.epoch);
        std::thread::spawn(move || {
            let result = crate::add_device(&home, &ask);
            // 일이 끝났다 — 이보다 먼저 묻기 시작한 답은 이제 옛 모습이다.
            let asked = epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            // 목록을 먼저 올리고 알린다(알림이 뜰 때 새 줄이 이미 보이게).
            let _ = proxy.send_event(Msg::Model(asked, crate::load(&home)));
            let _ = proxy.send_event(Msg::Added(result));
        });
    }

    /// 기기 칸에 포커스가 있을 때의 키 — 글자 · 편집 키 · 붙여넣기 · Enter(= Add) · Esc(포커스를 놓는다).
    fn add_key(&mut self, event: &winit::event::KeyEvent) {
        let primary = if cfg!(target_os = "macos") {
            self.mods.super_key()
        } else {
            self.mods.control_key()
        };
        let shift = self.mods.shift_key();
        let now_ms = view::clock_ms(Instant::now());
        let mut inv = Invalidations::default();
        // 한글 자판에서는 ⌘V가 글자로 온다 — 물리 키로 읽는다(설정 창과 같다).
        if primary {
            let letter = shortcut_letter(&event.logical_key, event.physical_key);
            let add = self.controls.add();
            match letter {
                Some('c') => {
                    if let Some(text) = add.input().and_then(|t| t.copy_selection()) {
                        let _ = nlink_plat::clipboard::set_text(&text);
                    }
                }
                // 먼저 클립보드에 올리고, 올라갔을 때만 잘라 낸다.
                Some('x') => {
                    if let Some(target) = add.input() {
                        if let Some(text) = target.copy_selection() {
                            if nlink_plat::clipboard::set_text(&text).is_ok() {
                                let _ = target.cut_selection(&mut inv);
                            }
                        }
                    }
                }
                // 사용자가 붙여넣기를 눌렀을 때만 클립보드를 읽는다. 앞뒤 빈칸 · 줄바꿈은 뗀다.
                Some('v') => {
                    if let (Ok(text), Some(target)) =
                        (nlink_plat::clipboard::get_text(), add.input())
                    {
                        target.paste(text.trim(), &mut inv);
                    }
                }
                Some('a') => {
                    add.on_key(&InputEvent::SelectAll);
                }
                Some('z') if shift => {
                    add.on_key(&InputEvent::Redo);
                }
                Some('z') => {
                    add.on_key(&InputEvent::Undo);
                }
                _ => return,
            }
            return self.request_redraw();
        }
        let ev = match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if !event.repeat {
                    self.controls.add().blur();
                    self.request_redraw();
                }
                return;
            }
            Key::Named(named) => match text_key(*named) {
                Some(TextKey::Key(key)) => InputEvent::Key {
                    key,
                    shift,
                    primary,
                },
                Some(TextKey::Char(c)) => InputEvent::Char { c, now_ms },
                None => return,
            },
            Key::Character(text) if !self.mods.alt_key() || cfg!(target_os = "macos") => {
                for c in text.chars() {
                    self.controls.add().on_key(&InputEvent::Char { c, now_ms });
                }
                return self.request_redraw();
            }
            _ => return,
        };
        self.controls.add().on_key(&ev);
        // Enter가 Add를 눌렀을 수 있다.
        match self.controls.add().take_ask() {
            Some(Ok(ask)) => self.add_device(ask),
            Some(Err(why)) => self.controls.added(&Err(why)),
            None => {}
        }
        self.request_redraw();
    }

    /// 설정 화면의 일꾼에게 일을 맡긴다(답은 `Msg::Pane`으로 온다).
    fn ask_pane(&mut self, job: PaneJob) {
        self.pane_seq += 1;
        if !matches!(job, PaneJob::Read) {
            self.pane_flags
                .switching
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        // 일꾼이 사라졌으면(있을 수 없다 — 창과 함께 산다) 스위치는 다음에 열 때 맞춰진다.
        if let Some(tx) = &self.pane_tx {
            let _ = tx.send((self.pane_seq, job));
        }
    }

    /// 설정 화면에서 고른 것을 반영하고 저장한다. 저장하지 못했으면 그 까닭을 돌려준다(화면에는 반영돼 있다).
    fn apply(&mut self, changes: &[crate::settings::Change]) -> Option<String> {
        let pairs: Vec<(&str, &str)> = changes.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let lang_before = self.prefs.lang;
        // 파일을 다시 읽어 고른 것만 고친다(창이 떠 있는 동안 밖에서 바뀐 값을 덮지 않는다).
        let saved = match &self.prefs_at {
            Some(path) => crate::prefs::Prefs::update(path, &pairs),
            None => Err(String::new()),
        };
        let problem = match saved {
            Ok(prefs) => {
                self.prefs = prefs;
                // 저장이 됐다 — 파일에는 이제 쓸 수 있는 값만 있다. 뜰 때 올린 알림은 맞지 않는다.
                if std::mem::take(&mut self.conf_noticed) {
                    self.notice = None;
                }
                None
            }
            Err(why) => {
                // 저장하지 못해도 화면에는 반영한다(이번 창 동안은 고른 대로 보인다) — 까닭은 설정 화면에.
                for (key, value) in &pairs {
                    let _ = self.prefs.set(key, value);
                }
                Some(if why.is_empty() {
                    crate::i18n::t(Text::SettingsNowhere).to_owned()
                } else {
                    why
                })
            }
        };
        self.theme_mode = self.prefs.theme;
        self.tune_alpha();
        self.apply_alpha();
        let os = self.window.as_ref().and_then(|w| {
            w.set_theme(match self.theme_mode {
                ThemeMode::System => None,
                ThemeMode::Light => Some(winit::window::Theme::Light),
                ThemeMode::Dark => Some(winit::window::Theme::Dark),
            });
            w.theme()
        });
        self.note_os_theme(os);
        self.follow_os_theme();
        if let Some(set) = &self.set_win {
            set.window.set_theme(match self.theme_mode {
                ThemeMode::System => None,
                ThemeMode::Light => Some(winit::window::Theme::Light),
                ThemeMode::Dark => Some(winit::window::Theme::Dark),
            });
        }
        let lang_changed = lang_before != self.prefs.lang;
        crate::i18n::set_lang(crate::i18n::resolve(
            self.prefs.lang,
            nexa_sys::locale::ui_language().as_deref(),
        ));
        // 글이 바뀌었을 수 있다 — 버튼을 새 언어로 다시 만든다.
        let mut old = std::mem::replace(
            &mut self.controls,
            view::Controls::with_confirm_ms(self.prefs.confirm_ms),
        );
        // 기기를 더하는 줄은 넘겨받는다(적던 글 · 고른 서비스 · 돌고 있는 일의 표시).
        self.controls.keep_add(&mut old);
        self.controls.set_copy_timing(
            self.prefs.copy_ms,
            self.prefs.flash_hold_ms,
            self.prefs.flash_ms,
        );
        self.controls.set_flash_shape(self.prefs.flash_shape);
        apply_scrollbars(&self.prefs);
        self.settings_btn.set_label(crate::i18n::t(Text::Settings));
        // 설정 창: 언어가 바뀌었으면 카드를 새 글로 다시 만들고(읽어 둔 값은 넘어간다), 아니면 값만 올린다
        // (입력 중인 글 상자와 포커스를 건드리지 않게).
        if lang_changed {
            self.settings.rebuild(&self.prefs, self.sys());
            if let Some(set) = &self.set_win {
                set.window.set_title(&settings_title());
            }
        } else {
            self.settings.sync(&self.prefs);
        }
        // 저장하지 못했으면 고른 카드에 까닭을 적는다(다음에 저장이 되면 사라진다).
        for (key, _) in &pairs {
            self.settings.set_problem(
                key,
                problem
                    .as_ref()
                    .map(|why| tf(Text::SettingsNotSaved, &[why])),
            );
        }
        self.sync_dock();
        self.redraw_settings();
        self.rows = compose(&self.model, self.notice.as_ref());
        self.controls.sync(&self.rows, Instant::now());
        self.sync_tray();
        self.request_redraw();
        problem
    }

    /// 동작을 따로 도는 스레드에서 시키고, 결과와 그 뒤의 상태를 화면 스레드로 넘긴다.
    fn start(&self, action: Action) {
        let (home, proxy) = (self.home.clone(), self.proxy.clone());
        let epoch = Epoch::clone(&self.epoch);
        // 결과 줄의 기기도 목록과 같게 — 붙인 이름, 없으면 ID 앞 8글자.
        let who = action.who(&self.model.names);
        std::thread::spawn(move || {
            let result = crate::act(&home, &action, who.as_deref());
            // 일이 끝났다 — 이보다 먼저 묻기 시작한 답은 이제 옛 모습이다.
            let asked = epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            let _ = proxy.send_event(Msg::Done(action.label(), result));
            let _ = proxy.send_event(Msg::Model(asked, crate::load(&home)));
        });
    }

    /// 한 장을 그려 창에 올린다. `Err` = 올리지 못한 까닭.
    fn paint(&mut self) -> Result<(), String> {
        // 숨은 창은 그리지 않는다(면이 없다 — 다시 보일 때 그린다).
        if self.veiled {
            return Ok(());
        }
        if self.surface.is_none() {
            self.take_surface()?;
        }
        let (Some(win), Some(surface)) = (self.window.clone(), self.surface.as_mut()) else {
            return Err("there is no window to draw into".to_owned());
        };
        let size = win.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Err("the window has no area".to_owned());
        };
        surface
            .resize(w, h)
            .map_err(|e| format!("cannot size the drawing buffer: {e}"))?;
        let mut buf = surface
            .buffer_mut()
            .map_err(|e| format!("cannot get the drawing buffer: {e}"))?;
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let mut dc = RasterCtx::new(&mut gfx, &self.font, self.scale);
            let frame = view::Frame {
                w: i32::try_from(size.width).unwrap_or(i32::MAX),
                h: i32::try_from(size.height).unwrap_or(i32::MAX),
                scale: self.scale,
                skip: self.scroll.skip,
            };
            self.scroll.hidden =
                view::paint(&mut dc, &self.theme, &self.rows, &mut self.controls, frame);
            // 머리띠 오른쪽의 Settings 버튼.
            #[allow(clippy::cast_possible_truncation)]
            let px = |v: f32| (v * frame.scale).round() as i32;
            let line_h = nexa_ctl::draw::DrawCtx::text_height(&mut dc) + px(6.0);
            let width =
                nexa_ctl::draw::DrawCtx::text_width(&mut dc, self.settings_btn.label()) + px(24.0);
            let mut inv = Invalidations::default();
            self.settings_btn.set_scale(frame.scale);
            self.settings_btn.set_bounds(
                Rect::new(frame.w - px(14.0) - width, px(5.0), width, line_h),
                &mut inv,
            );
            self.settings_btn.paint(&mut dc, &self.theme);
        }
        buf.present()
            .map_err(|e| format!("cannot show the drawn frame: {e}"))?;
        Ok(())
    }

    /// 시험(`--frames`)이 세는 한 장이 그려졌다 — 다 그렸으면 알리고 띄워 두기를 시작한다.
    fn frame_done(&mut self) {
        let ready = self.loaded && !self.await_pane;
        let (Some(left @ 1..), true) = (&mut self.frames_left, ready) else {
            return;
        };
        *left -= 1;
        if *left != 0 {
            self.request_redraw();
            self.redraw_settings();
            return;
        }
        // 시험 스크립트가 이 줄을 보고 화면을 찍는다. 띄워 두는 동안에도 이벤트 루프는 돈다(멈춰 있으면 창을
        // 찍는 쪽이 답을 못 받고, 마지막 장이 화면에 오르지 않는 OS도 있다) — 끝은 `about_to_wait`가 본다.
        eprintln!("frames presented");
        self.hold_until = Some(Instant::now() + self.hold);
        if self.then_hide {
            // 여닫기를 되풀이한 뒤에 잰다 — 한 번만 숨기면 여닫을 때마다 쌓이는 것이 보이지 않는다.
            let mut drawn = 0;
            for _ in 0..HIDE_ROUNDS {
                self.veil();
                self.unveil();
                drawn += u32::from(self.paint().is_ok());
            }
            self.veil();
            eprintln!("window hidden after {drawn} of {HIDE_ROUNDS} rounds drawn");
        }
    }

    /// OS의 지금 모습(고를 것의 괄호에 적는다) — 언어와 밝게/어둡게.
    fn sys(&self) -> Sys {
        Sys {
            lang: crate::i18n::resolve(
                crate::prefs::LangMode::System,
                nexa_sys::locale::ui_language().as_deref(),
            ),
            dark: self.os_dark,
        }
    }

    /// 창이 돌려준 테마를 OS의 값으로 적어 둔다 — OS를 따르는 동안에만(테마를 정한 창은 OS가 아니라
    /// 정한 값을 돌려준다 · 그때는 마지막으로 본 OS 값을 그대로 둔다).
    fn note_os_theme(&mut self, seen: Option<winit::window::Theme>) {
        if self.theme_mode == ThemeMode::System {
            self.win_dark = seen.map(|t| t == winit::window::Theme::Dark);
        }
        self.retheme();
    }

    /// 두 원천(창의 값 · OS에 물은 값)에서 OS의 밝게/어둡게를 고르고, 테마가 달라졌으면 다시 그린다.
    /// "시스템"을 따르지 않는 동안에는 마지막으로 안 OS 값을 그대로 둔다(설정 창의 "System (…)" 글이 쓴다).
    fn retheme(&mut self) {
        let before = (self.os_dark, self.theme.is_dark);
        if self.theme_mode == ThemeMode::System {
            self.os_dark =
                crate::ostheme::system_dark(self.os_asked, self.win_dark, crate::ostheme::OS_FIRST);
        }
        self.theme = theme_for(self.theme_mode, self.os_dark);
        if before != (self.os_dark, self.theme.is_dark) {
            // 고를 것의 괄호 글("System (Dark)")과 알림 색도 따라간다.
            self.settings.rebuild(&self.prefs, self.sys());
            self.request_redraw();
            self.redraw_settings();
        }
    }

    /// "시스템"을 따르는 동안 OS의 값을 알아 오고(필요할 때만 묻는다), 바뀌는 것을 지켜볼지 정한다.
    /// 창을 띄운 뒤 · 설정이 바뀐 뒤 · 숨겼던 창을 다시 보일 때 부른다.
    fn follow_os_theme(&mut self) {
        self.ask_os();
        let system = self.theme_mode == ThemeMode::System;
        // Linux: 창이 값을 주지 않아 명령으로 묻는 동안에만, 그리고 보이는 동안에만 dconf 폴더를 지켜본다.
        let watch = crate::ostheme::polls(system, self.veiled, crate::ostheme::OS_POLLS)
            && crate::ostheme::asks(system, self.win_dark, crate::ostheme::OS_FIRST);
        self.theme_watch.set(watch);
        self.theme_next = Instant::now() + crate::ostheme::POLL;
    }

    /// OS에 밝게/어둡게를 묻는다 — Windows는 레지스트리를 그 자리에서 읽고(≈ µs), 그 밖은 명령을 일꾼 스레드에서
    /// 돌려 답을 `Msg::OsTheme`으로 받는다(화면 스레드를 막지 않는다).
    fn ask_os(&mut self) {
        let system = self.theme_mode == ThemeMode::System;
        if !crate::ostheme::asks(system, self.win_dark, crate::ostheme::OS_FIRST) {
            return;
        }
        if cfg!(windows) {
            self.os_asked = nexa_sys::os_theme::prefers_dark();
            return self.retheme();
        }
        if std::mem::replace(&mut self.os_asking, true) {
            return;
        }
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("nlink-os-theme".to_owned())
            .spawn(move || {
                let dark = nlink_plat::theme::prefers_dark(nlink_plat::platform::OS_KIND);
                let _ = proxy.send_event(Msg::OsTheme(dark));
            });
        if spawned.is_err() {
            self.os_asking = false;
        }
    }

    /// 가끔 다시 본다(보이는 창이 "시스템"을 따르는 동안만 — `ostheme::polls`): Windows는 레지스트리를 다시 읽고,
    /// Linux는 지켜보던 폴더가 바뀌었을 때만 다시 묻는다. 다음에 깨어날 때를 돌려준다(볼 일이 없으면 `None`).
    fn theme_tick(&mut self, now: Instant) -> Option<Instant> {
        let system = self.theme_mode == ThemeMode::System;
        if !crate::ostheme::polls(system, self.veiled, crate::ostheme::OS_POLLS) {
            return None;
        }
        // Linux에서 창이 값을 주는 데스크톱은 `ThemeChanged`가 온다 — 지켜보지 않으면 깨어날 일도 없다.
        if !cfg!(windows) && !self.theme_watch.is_on() {
            return None;
        }
        if now >= self.theme_next {
            self.theme_next = now + crate::ostheme::POLL;
            if cfg!(windows) || self.theme_watch.changed() {
                self.ask_os();
            }
        }
        Some(self.theme_next)
    }

    /// Dock 아이콘을 설정(`ui.dock_icon`)에 맞춘다(macOS). 숨기는 것은 **트레이 아이콘이 OS에 올라 있을 때만**
    /// 이다 — 없으면 창을 다시 열 길이 없다. 같은 상태를 두 번 청하지 않는다. OS 호출은 `nexa-tray`가 한다
    /// (Windows · Linux에서는 아무 일도 하지 않는다 — Linux의 Dock은 `.desktop`이 정한다).
    fn sync_dock(&mut self) {
        let tray = self
            .tray
            .as_ref()
            .is_some_and(nexa_tray::TrayHandle::is_shown);
        self.settings.set_tray(tray);
        if !cfg!(target_os = "macos") {
            return;
        }
        let want = dock_visible(self.prefs.dock_icon, tray);
        if self.dock_shown != Some(want) && nexa_tray::set_dock_visible(want) {
            self.dock_shown = Some(want);
        }
    }

    fn redraw_settings(&self) {
        if let Some(set) = &self.set_win {
            set.window.request_redraw();
        }
    }

    /// 설정 창을 연다 — 이미 열려 있으면 앞으로 가져온다.
    fn open_settings(&mut self, el: &ActiveEventLoop) {
        if let Some(set) = &self.set_win {
            set.window.set_minimized(false);
            set.window.focus_window();
            return;
        }
        let Some(ctx) = &self.ctx else { return };
        let icon = winit::window::Icon::from_rgba(
            crate::tray::app_icon(&self.model.agent, ICON_SMALL),
            ICON_SMALL,
            ICON_SMALL,
        )
        .ok();
        let attrs = Window::default_attributes()
            .with_title(settings_title())
            .with_inner_size(winit::dpi::LogicalSize::new(820.0, 600.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(720.0, 360.0))
            .with_window_icon(icon)
            .with_theme(match self.theme_mode {
                ThemeMode::System => None,
                ThemeMode::Light => Some(winit::window::Theme::Light),
                ThemeMode::Dark => Some(winit::window::Theme::Dark),
            });
        // 못 열어도 주 창은 그대로 둔다(시험이면 실패로 끝낸다).
        let opened = open_window(el, attrs).and_then(|win| {
            let win = Rc::new(win);
            softbuffer::Surface::new(ctx, win.clone())
                .map(|surface| SetWin {
                    surface,
                    window: win,
                })
                .map_err(|e| format!("cannot draw into the settings window: {e}"))
        });
        match opened {
            Ok(set) => {
                // 글 상자가 있는 창이다 — 조합하는 글(한글)을 받는다.
                set.window.set_ime_allowed(true);
                set.window.request_redraw();
                self.set_win = Some(set);
                self.apply_alpha();
                // 열 때마다 OS에 다시 묻는다(밖에서 켜고 껐을 수 있다). 답이 오기 전에는 지난번 값을 보인다.
                self.ask_pane(PaneJob::Read);
            }
            Err(why) if self.frames_left.is_some() => self.fail(el, why),
            Err(why) => {
                self.notice = Some(Row::new(Tone::Bad, why));
                self.conf_noticed = false;
                self.rows = compose(&self.model, self.notice.as_ref());
                self.controls.sync(&self.rows, Instant::now());
                self.request_redraw();
            }
        }
    }

    fn close_settings(&mut self) {
        self.picker = None;
        // 닫힌 창은 파일을 보지 않는다(다시 Edit JSON을 누르면 새로 적고 본다).
        self.json_watch = None;
        self.settings.dismiss();
        self.set_win = None;
        // 닫힌 창은 포커스를 잃었다고 알리지 않을 수 있다.
        if self.alpha.set_settings(false, Instant::now()) {
            self.apply_alpha();
        }
    }

    /// 투명도의 설정값(유예 시간 · 설정 창이 주 창을 활성으로 지키는가)을 포커스 상태에 알린다.
    fn tune_alpha(&mut self) {
        self.alpha.configure(
            self.prefs.blur_grace_ms,
            self.prefs.dialog_keeps_active,
            Instant::now(),
        );
    }

    /// 창 투명도를 지금의 포커스와 설정대로 건다(주 창 = 포커스에 따라 · 설정 창 = 늘 "포커스 있음" 값).
    /// 스스로 끝나는 시험 창(`--frames`)에는 걸지 않는다 — CI가 찍는 그림이 설정에 따라 달라지지 않게.
    fn apply_alpha(&self) {
        if self.frames_left.is_some() {
            return;
        }
        let main = self
            .alpha
            .main_pct(self.prefs.transparency, self.prefs.transparency_blur);
        if let Some(win) = &self.window {
            crate::alpha::apply(win, main);
        }
        if let Some(set) = &self.set_win {
            crate::alpha::apply(&set.window, self.prefs.transparency);
        }
    }

    /// 설정 창에 온 이벤트.
    fn settings_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        if let WindowEvent::Focused(focused) = event {
            if self.alpha.set_settings(focused, Instant::now()) {
                self.apply_alpha();
            }
            // 형제 nexa-sql과 같다: 돌아오면 밖에서 바뀌었을 수 있는 것(로그인 항목 · 서비스 · 릴레이)을 다시 읽고,
            // 떠나면 끌던 것을 놓고 · 올려 둔 것을 풀고 · 열린 목록을 닫는다(`ui.menus_close_on_blur`).
            if focused {
                self.ask_pane(PaneJob::Read);
                self.redraw_settings();
            } else {
                let out = self.settings.window_blurred();
                self.on_settings(out);
            }
        }
        // 파일 선택기가 떠 있으면 입력과 그림은 그것의 것이다(창 닫기만 그대로).
        if self.picker.is_some() && !matches!(event, WindowEvent::CloseRequested) {
            return self.picker_event(el, event);
        }
        match event {
            WindowEvent::CloseRequested => self.close_settings(),
            WindowEvent::ModifiersChanged(mods) => self.mods = mods.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => self.settings_key(&event),
            WindowEvent::Ime(winit::event::Ime::Preedit(text, _)) => {
                let mut inv = Invalidations::default();
                if let Some(target) = self.settings.input_target() {
                    target.set_preedit(&text, &mut inv);
                }
                self.redraw_settings();
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                let mut inv = Invalidations::default();
                if let Some(target) = self.settings.input_target() {
                    target.set_preedit("", &mut inv);
                }
                let now_ms = view::clock_ms(Instant::now());
                for c in text.chars() {
                    let out = self.settings.on_event(&InputEvent::Char { c, now_ms });
                    self.on_settings(out);
                }
                self.redraw_settings();
            }
            WindowEvent::CursorMoved { position, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.set_cursor = (position.x as i32, position.y as i32);
                }
                let (x, y) = self.set_cursor;
                let out = self.settings.on_event(&InputEvent::MouseMove { x, y });
                self.on_settings(out);
            }
            WindowEvent::CursorLeft { .. } => {
                // 끄는 중(경계 · 스크롤 막대)에 창 밖으로 나간 것은 떠난 것이 아니다 — 손을 따라간다.
                if self.settings.dragging() {
                    return;
                }
                let mut out = self
                    .settings
                    .on_event(&InputEvent::MouseMove { x: -1, y: -1 });
                out.redraw |= self.settings.pointer_gone();
                self.on_settings(out);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = self.set_cursor;
                let out = self.settings.on_event(&match state {
                    ElementState::Pressed => InputEvent::MouseDown {
                        x,
                        y,
                        shift: self.mods.shift_key(),
                        // ⌘(macOS) · Ctrl(그 밖) — 복사 버튼과 함께 누르면 보이는 설정 전부를 복사한다.
                        primary: if cfg!(target_os = "macos") {
                            self.mods.super_key()
                        } else {
                            self.mods.control_key()
                        },
                    },
                    ElementState::Released => InputEvent::MouseUp { x, y },
                });
                self.on_settings(out);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // 휠 한 칸 = 60 논리 픽셀 · 터치패드는 받은 픽셀 그대로. 위로 굴리면 양수가 온다.
                let scale = f64::from(self.scale);
                #[allow(clippy::cast_possible_truncation)]
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (f64::from(-y) * 60.0 * scale) as i32,
                    MouseScrollDelta::PixelDelta(p) => -p.y as i32,
                };
                let (x, y) = self.set_cursor;
                // 커서 아래에만 — 목록 위가 아니면 밀리지 않는다.
                if self.settings.wheel(Point { x, y }, dy) {
                    self.redraw_settings();
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.redraw_settings();
            }
            WindowEvent::RedrawRequested => match self.paint_settings() {
                Err(why) if self.trial_settings => self.fail(el, why),
                Err(_) => {}
                Ok(()) if self.trial_settings => self.frame_done(),
                Ok(()) => {}
            },
            _ => {}
        }
    }

    /// 설정 창의 키 — 글 상자로 가는 글자 · 편집 키 · 붙여넣기와, Esc(물릴 것이 없으면 창을 닫는다).
    fn settings_key(&mut self, event: &winit::event::KeyEvent) {
        let primary = if cfg!(target_os = "macos") {
            self.mods.super_key()
        } else {
            self.mods.control_key()
        };
        let shift = self.mods.shift_key();
        let now_ms = view::clock_ms(Instant::now());
        let key = |key| InputEvent::Key {
            key,
            shift,
            primary,
        };
        // 한글 자판에서는 ⌘C가 "ㅊ"으로 온다 — 글자가 ASCII가 아니면 물리 키로 읽는다(형제 nexa-sql의 input.rs).
        if primary {
            if let Some(letter) = shortcut_letter(&event.logical_key, event.physical_key) {
                return self.settings_shortcut(letter, shift);
            }
        }
        let ev = match &event.logical_key {
            // 누르고 있어 되풀이되는 Esc는 받지 않는다(물리고 이어서 창까지 닫지 않게).
            Key::Named(NamedKey::Escape) => {
                if !event.repeat && !self.settings.escape() {
                    self.close_settings();
                }
                self.redraw_settings();
                return;
            }
            // 단축키가 아닌 ⌘/Ctrl 조합은 글 상자에 글자로 넣지 않는다.
            Key::Character(_) if primary => return,
            Key::Named(named) => match text_key(*named) {
                Some(TextKey::Key(k)) => key(k),
                Some(TextKey::Char(c)) => InputEvent::Char { c, now_ms },
                None => return,
            },
            // 조합 중인 글(한글)은 `Ime`로 온다 — 여기는 그대로 들어오는 글자만.
            Key::Character(text) if !self.mods.alt_key() || cfg!(target_os = "macos") => {
                for c in text.chars() {
                    let out = self.settings.on_event(&InputEvent::Char { c, now_ms });
                    self.on_settings(out);
                }
                self.redraw_settings();
                return;
            }
            _ => return,
        };
        let out = self.settings.on_event(&ev);
        self.on_settings(out);
        self.redraw_settings();
    }

    /// ⌘ / Ctrl과 함께 누른 글자 — 복사 · 잘라내기 · 붙여넣기 · 모두 고르기 · 되돌리기 · 창 닫기(W).
    fn settings_shortcut(&mut self, letter: char, shift: bool) {
        let mut inv = Invalidations::default();
        let out = match letter {
            'w' => return self.close_settings(),
            'c' => {
                if let Some(text) = self
                    .settings
                    .input_target()
                    .and_then(|t| t.copy_selection())
                {
                    // ASCII가 아닌 글은 올리지 못한다(`nlink-plat`의 한계) — 조용히 넘어간다.
                    let _ = nlink_plat::clipboard::set_text(&text);
                }
                return;
            }
            'x' => {
                // 먼저 클립보드에 올리고, 올라갔을 때만 잘라 낸다 — 올리지 못하면 글이 사라지지 않게.
                let Some(target) = self.settings.input_target() else {
                    return;
                };
                let Some(text) = target.copy_selection() else {
                    return;
                };
                if nlink_plat::clipboard::set_text(&text).is_err() {
                    return;
                }
                let _ = target.cut_selection(&mut inv);
                self.settings
                    .on_event(&InputEvent::MouseMove { x: -1, y: -1 })
            }
            'v' => {
                // 사용자가 붙여넣기를 눌렀을 때만 클립보드를 읽는다.
                let Ok(text) = nlink_plat::clipboard::get_text() else {
                    return;
                };
                if let Some(target) = self.settings.input_target() {
                    target.paste(&text, &mut inv);
                }
                self.settings
                    .on_event(&InputEvent::MouseMove { x: -1, y: -1 })
            }
            'a' => self.settings.on_event(&InputEvent::SelectAll),
            'z' if shift => self.settings.on_event(&InputEvent::Redo),
            'z' => self.settings.on_event(&InputEvent::Undo),
            _ => return,
        };
        self.on_settings(out);
        self.redraw_settings();
    }

    /// 설정 창에서 일어난 일을 한다 — 저장 · 로그인 항목 · 릴레이 · 키 복사.
    fn on_settings(&mut self, out: Outcome) {
        if out.redraw {
            self.redraw_settings();
        }
        // 경계 위(끄는 중 포함)에서는 좌우 화살표 — 바뀔 때만 OS에 알린다.
        let resizing = self.settings.resizing();
        if std::mem::replace(&mut self.set_resizing, resizing) != resizing {
            if let Some(set) = &self.set_win {
                set.window.set_cursor(if resizing {
                    winit::window::CursorIcon::ColResize
                } else {
                    winit::window::CursorIcon::Default
                });
            }
        }
        if !out.changes.is_empty() {
            self.apply(&out.changes);
        }
        // 켜고 끄는 일은 일꾼이 한다 — 답이 오면 된 대로 다시 보인다(못 했으면 제자리로 돌아간다).
        if !out.logins.is_empty() {
            self.ask_pane(PaneJob::Logins(out.logins));
        }
        if let Some(pick) = out.relay {
            self.ask_pane(PaneJob::Relay(pick));
        }
        if let Some(port) = out.port {
            self.open_picker(port);
        }
        if out.edit_json {
            self.edit_json();
        }
        if out.close {
            self.close_settings();
        }
        if let Some(key) = out.copy {
            // 클립보드에 실제로 올라간 뒤에만 체크와 알림을 보인다.
            let done = match &out.copy_all {
                // Shift · ⌘/Ctrl과 함께 눌렀다 — 보이는 설정 전부(카드마다 두 줄).
                Some(text) => nlink_plat::clipboard::set_lines(text).map(|()| {
                    let count = text.lines().filter(|l| !l.starts_with('#')).count();
                    self.settings.copied_all(key, count, Instant::now());
                }),
                None => nlink_plat::clipboard::set_text(key)
                    .map(|()| self.settings.copied(key, Instant::now())),
            };
            if let Err(e) = done {
                self.settings.set_problem(key, Some(copy_failure(&e)));
            }
            self.redraw_settings();
        }
    }

    /// Edit JSON: 설정을 `ui.conf` 옆의 `ui.json`으로 적어 OS가 `.json`에 이어 둔 프로그램으로 열고, 저장을 본다
    /// (형제 nexa-sql `edit_settings_json` · nexa-dir3와 같은 일 — 설정 파일 자체는 그대로 `ui.conf`다).
    fn edit_json(&mut self) {
        let Some(conf) = self.prefs_at.clone() else {
            self.settings
                .set_status(crate::i18n::t(Text::SettingsNowhere).to_owned(), false);
            return self.redraw_settings();
        };
        let file = conf.with_extension("json");
        let opened = crate::portable::write_edit_json(&conf, &file).and_then(|base| {
            nlink_plat::open::open_file(&file, nlink_plat::platform::OS_KIND).map(|()| base)
        });
        match opened {
            Ok(base) => {
                self.json_watch = Some(JsonWatch {
                    base,
                    seen: modified(&file),
                    next: Instant::now() + JSON_POLL,
                    file: file.clone(),
                });
                self.settings
                    .set_status(tf(Text::JsonOpened, &[&file.display()]), true);
            }
            // 적었지만 열지 못했을 수도 있다 — 까닭에 프로그램이 보인다. 파일은 설정 폴더의 `ui.json`이다.
            Err(why) => self.settings.set_status(why, false),
        }
        self.redraw_settings();
    }

    /// 열어 둔 JSON이 저장됐는지 본다(1초마다) — 저장됐으면 가져오기와 같은 길로 들인다. 다음에 볼 때를 돌려준다.
    fn json_tick(&mut self, now: Instant) -> Option<Instant> {
        let watch = self.json_watch.as_mut()?;
        if now < watch.next {
            return Some(watch.next);
        }
        watch.next = now + JSON_POLL;
        let next = watch.next;
        let seen = modified(&watch.file);
        if seen.is_none() || seen == watch.seen {
            return Some(next);
        }
        watch.seen = seen;
        let file = watch.file.clone();
        // 편집기에서 달라진 줄만 들인다 — JSON 파일에는 모든 키가 있어서 통째로 견주면
        // 그동안 창에서 바꾼 값이 되돌아간다. 견줄 상대는 파일의 설정이다(`disk_prefs`).
        let read = disk_prefs(self.prefs_at.as_deref(), &self.prefs).and_then(|disk| {
            let text = crate::portable::read_file(&file)?;
            crate::portable::read_json_since(&disk, &watch.base, &text)
                .map(|found| (found, text))
                .map_err(|e| format!("{}: {e}", file.display()))
        });
        let (text, ok) = match read {
            Ok((found, text)) => {
                let unsaved = if found.changed.is_empty() {
                    None
                } else {
                    self.apply(&found.changed)
                };
                match unsaved {
                    // 저장하지 못했으면 기준을 옮기지 않는다 — 편집기에서 그대로 다시 저장하면 다시 들인다.
                    Some(why) => (tf(Text::SettingsNotSaved, &[&why]), false),
                    None => {
                        // 읽혀서 들어간 글이 다음 기준이다(읽지 못한 글도 기준이 되지 않는다).
                        if let Some(watch) = self.json_watch.as_mut() {
                            watch.base = text;
                        }
                        (import_report(Text::JsonReloaded, &file, &found), true)
                    }
                }
            }
            Err(why) => (why, false),
        };
        self.settings.set_status(text, ok);
        self.redraw_settings();
        Some(next)
    }

    /// 설정을 내보낼 자리 · 가져올 파일을 고르는 선택기를 설정 창 자리에 띄운다.
    fn open_picker(&mut self, port: Port) {
        self.picker = Some((
            Box::new(crate::picker::settings_file(port == Port::Export, None)),
            port,
        ));
        // 경계 위에서 바꿔 둔 커서를 되돌린다(선택기는 경계를 모른다).
        if std::mem::take(&mut self.set_resizing) {
            if let Some(set) = &self.set_win {
                set.window.set_cursor(winit::window::CursorIcon::Default);
            }
        }
        self.redraw_settings();
    }

    /// 파일 선택기가 떠 있는 동안 설정 창에 온 이벤트.
    fn picker_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        let now_ms = view::clock_ms(Instant::now());
        let ev = match event {
            WindowEvent::ModifiersChanged(mods) => {
                self.mods = mods.state();
                return;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => return self.picker_key(&event),
            WindowEvent::Ime(winit::event::Ime::Preedit(text, _)) => {
                let mut inv = Invalidations::default();
                if let Some(target) = self.picker.as_mut().and_then(|p| p.0.focused_textbox()) {
                    target.set_preedit(&text, &mut inv);
                }
                return self.redraw_settings();
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                let mut inv = Invalidations::default();
                if let Some(target) = self.picker.as_mut().and_then(|p| p.0.focused_textbox()) {
                    target.set_preedit("", &mut inv);
                }
                for c in text.chars() {
                    self.picker_feed(&InputEvent::Char { c, now_ms });
                }
                return;
            }
            WindowEvent::CursorMoved { position, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.set_cursor = (position.x as i32, position.y as i32);
                }
                let (x, y) = self.set_cursor;
                InputEvent::MouseMove { x, y }
            }
            WindowEvent::CursorLeft { .. } => InputEvent::MouseMove { x: -1, y: -1 },
            WindowEvent::MouseInput { state, button, .. } => {
                let (x, y) = self.set_cursor;
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => InputEvent::MouseDown {
                        x,
                        y,
                        shift: self.mods.shift_key(),
                        primary: if cfg!(target_os = "macos") {
                            self.mods.super_key()
                        } else {
                            self.mods.control_key()
                        },
                    },
                    (MouseButton::Left, ElementState::Released) => InputEvent::MouseUp { x, y },
                    (MouseButton::Right, ElementState::Pressed) => InputEvent::RightDown { x, y },
                    _ => return,
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // 선택기는 휠의 원래 값을 받는다(한 칸 = 120 · 터치패드의 픽셀은 네 배 — 형제 nexa-clip과 같은 셈).
                #[allow(clippy::cast_possible_truncation)]
                let raw = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        (f64::from(y) * f64::from(nexa_ctl::event::WHEEL_DELTA)) as i32
                    }
                    MouseScrollDelta::PixelDelta(p) => (p.y * 4.0) as i32,
                };
                if raw == 0 {
                    return;
                }
                InputEvent::Wheel { delta: raw }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                return self.redraw_settings();
            }
            WindowEvent::RedrawRequested => {
                return match self.paint_settings() {
                    Err(why) if self.trial_settings => self.fail(el, why),
                    _ => {}
                };
            }
            _ => return,
        };
        self.picker_feed(&ev);
    }

    /// 선택기에 입력 하나를 넘기고, 그것이 낸 답(고름 · 취소 · 복사)을 한다.
    fn picker_feed(&mut self, ev: &InputEvent) {
        let Some((picker, _)) = &mut self.picker else {
            return;
        };
        let mut inv = Invalidations::default();
        picker.on_event(ev, &mut inv);
        let action = picker.take_action();
        self.redraw_settings();
        self.picker_action(action);
    }

    /// 선택기의 키 — 글자 · 편집 키 · Esc(선택기가 스스로 물리거나 취소한다)와 ⌘ / Ctrl 단축키.
    fn picker_key(&mut self, event: &winit::event::KeyEvent) {
        let primary = if cfg!(target_os = "macos") {
            self.mods.super_key()
        } else {
            self.mods.control_key()
        };
        let shift = self.mods.shift_key();
        let now_ms = view::clock_ms(Instant::now());
        if primary {
            if let Some(letter) = shortcut_letter(&event.logical_key, event.physical_key) {
                return self.picker_shortcut(letter, shift);
            }
        }
        match &event.logical_key {
            // Esc는 열린 것(목록 · 경로 입력 · 메뉴)부터 물리고, 물릴 것이 없으면 취소다.
            Key::Named(NamedKey::Escape) if !event.repeat => {
                if let Some((picker, _)) = &mut self.picker {
                    if crate::picker::escape(picker) {
                        self.picker = None;
                    }
                }
                self.redraw_settings();
            }
            // 누르고 있는 Enter · Delete는 확인을 채우지 못한다.
            Key::Named(named)
                if picker_drops_repeat(
                    *named,
                    event.repeat,
                    self.picker
                        .as_ref()
                        .is_some_and(|p| p.0.focused_textbox_ref().is_some()),
                ) => {}
            Key::Named(named) => match text_key(*named) {
                Some(TextKey::Key(key)) => self.picker_feed(&InputEvent::Key {
                    key,
                    shift,
                    primary,
                }),
                Some(TextKey::Char(c)) => self.picker_feed(&InputEvent::Char { c, now_ms }),
                None => {}
            },
            // 단축키가 아닌 ⌘/Ctrl 조합은 글 상자에 글자로 넣지 않는다.
            Key::Character(_) if primary => {}
            Key::Character(text) if !self.mods.alt_key() || cfg!(target_os = "macos") => {
                for c in text.chars() {
                    self.picker_feed(&InputEvent::Char { c, now_ms });
                }
            }
            _ => {}
        }
    }

    /// 선택기에서 ⌘ / Ctrl과 함께 누른 글자 — 글 상자의 복사 · 잘라내기 · 붙여넣기 · 모두 고르기 · 되돌리기와 W(취소).
    fn picker_shortcut(&mut self, letter: char, shift: bool) {
        let mut inv = Invalidations::default();
        let Some((picker, _)) = &mut self.picker else {
            return;
        };
        match letter {
            'w' => self.picker = None,
            'c' => {
                if let Some(text) = picker
                    .focused_textbox_ref()
                    .and_then(nexa_ctl::controls::textbox::TextBox::copy_selection)
                {
                    let _ = nlink_plat::clipboard::set_text(&text);
                }
                return;
            }
            'x' => {
                // 먼저 클립보드에 올리고, 올라갔을 때만 잘라 낸다.
                let Some(target) = picker.focused_textbox() else {
                    return;
                };
                let Some(text) = target.copy_selection() else {
                    return;
                };
                if nlink_plat::clipboard::set_text(&text).is_err() {
                    return;
                }
                let _ = target.cut_selection(&mut inv);
            }
            'v' => {
                // 사용자가 붙여넣기를 눌렀을 때만 클립보드를 읽는다.
                let Ok(text) = nlink_plat::clipboard::get_text() else {
                    return;
                };
                if let Some(target) = picker.focused_textbox() {
                    target.paste(&text, &mut inv);
                }
            }
            'a' => return self.picker_feed(&InputEvent::SelectAll),
            'z' if shift => return self.picker_feed(&InputEvent::Redo),
            'z' => return self.picker_feed(&InputEvent::Undo),
            _ => return,
        }
        self.redraw_settings();
    }

    fn picker_action(&mut self, action: nexa_dlg::PickerAction) {
        use nexa_dlg::PickerAction as A;
        let file = match action {
            A::None => return,
            A::Cancel => {
                self.picker = None;
                return self.redraw_settings();
            }
            A::CopyText(text) => {
                // ASCII가 아닌 글은 올리지 못한다(`nlink-plat`의 한계) — 조용히 넘어간다.
                let _ = nlink_plat::clipboard::set_text(&text);
                return;
            }
            A::Confirm(file) => file,
            // 하나만 고르게 띄운다 — 여럿이 와도 첫 파일만 쓴다.
            A::ConfirmMany(files) => match files.into_iter().next() {
                Some(file) => file,
                None => return,
            },
        };
        if let Some((_, port)) = self.picker.take() {
            self.port_settings(port, &file);
        }
    }

    /// 고른 파일로 설정을 내보내거나, 그 파일의 설정을 들인다 — 결과는 설정 창의 맨 아래 줄에.
    /// 들일 때는 명령줄(`--import`)과 같은 길을 간다: 아는 키의 받을 수 있는 값만, 바뀌는 것만 저장한다.
    fn port_settings(&mut self, port: Port, file: &std::path::Path) {
        let (text, ok) = match port {
            // 명령줄(`--export`)과 같은 길: 설정 파일을 읽어 적는다 — 읽지 못하면 실패고, 설정 파일 자신에는
            // 적지 않는다. 설정 폴더가 없을 때만 창이 쥔 값을 적는다.
            Port::Export => {
                let wrote = match &self.prefs_at {
                    Some(conf) => crate::portable::export_to(conf, file).map(|(count, _)| count),
                    None => crate::portable::write_json(&self.prefs, file),
                };
                match wrote {
                    Ok(count) => (tf(Text::Exported, &[&count, &file.display()]), true),
                    Err(why) => (why, false),
                }
            }
            Port::Import => {
                let read = disk_prefs(self.prefs_at.as_deref(), &self.prefs).and_then(|disk| {
                    let text = crate::portable::read_file(file)?;
                    crate::portable::read_json(&disk, &text)
                        .map_err(|e| format!("{}: {e}", file.display()))
                });
                match read {
                    Ok(found) => {
                        // 저장하지 못했으면 가져왔다고 하지 않는다(화면에만 반영됐다).
                        let unsaved = if found.changed.is_empty() {
                            None
                        } else {
                            self.apply(&found.changed)
                        };
                        import_status(file, &found, unsaved.as_deref())
                    }
                    Err(why) => (why, false),
                }
            }
        };
        self.settings.set_status(text, ok);
        self.redraw_settings();
    }

    /// 설정 창에 한 장을 그려 올린다.
    fn paint_settings(&mut self) -> Result<(), String> {
        let Some(set) = self.set_win.as_mut() else {
            return Ok(());
        };
        let size = set.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Err("the settings window has no area".to_owned());
        };
        #[allow(clippy::cast_possible_truncation)]
        let scale = set.window.scale_factor() as f32;
        set.surface
            .resize(w, h)
            .map_err(|e| format!("cannot size the drawing buffer: {e}"))?;
        let mut buf = set
            .surface
            .buffer_mut()
            .map_err(|e| format!("cannot get the drawing buffer: {e}"))?;
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let mut dc = RasterCtx::new(&mut gfx, &self.font, scale);
            let area = (
                i32::try_from(size.width).unwrap_or(i32::MAX),
                i32::try_from(size.height).unwrap_or(i32::MAX),
            );
            if let Some((picker, _)) = &mut self.picker {
                let full = nexa_ctl::geom::Rect::new(0, 0, area.0, area.1);
                let mut inv = Invalidations::default();
                nexa_ctl::draw::DrawCtx::fill_rect(&mut dc, full, self.theme.window_bg);
                picker.set_scale(scale);
                picker.set_bounds(full, &mut inv);
                picker.paint(&mut dc, &self.theme);
            } else {
                self.settings
                    .paint(&mut dc, &self.theme, area, scale, Instant::now());
            }
        }
        buf.present()
            .map_err(|e| format!("cannot show the drawn frame: {e}"))
    }
}

/// Edit JSON으로 열어 둔 파일.
#[derive(Debug)]
struct JsonWatch {
    file: PathBuf,
    /// 마지막으로 적었거나 읽어 들인 글 — 다음 저장에서 "편집기가 무엇을 바꿨나"의 기준.
    base: String,
    /// 마지막으로 본 고친 시각.
    seen: Option<std::time::SystemTime>,
    /// 다음에 볼 때.
    next: Instant,
}

/// 열어 둔 JSON을 보는 간격(형제 nexa-sql과 같다).
const JSON_POLL: Duration = Duration::from_millis(1000);

fn modified(file: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

/// 가져오기의 결과 줄과 잘 됐는가 — 저장하지 못했으면(`unsaved` = 까닭) 실패로 알린다.
fn import_status(
    file: &std::path::Path,
    found: &crate::portable::Import,
    unsaved: Option<&str>,
) -> (String, bool) {
    match unsaved {
        Some(why) => (tf(Text::SettingsNotSaved, &[&why]), false),
        None => (import_report(Text::Imported, file, found), true),
    }
}

/// 선택기에서 누르고 있어 되풀이되는 키를 버릴 것인가(순수). Enter와 Delete는 선택기에서 확인을 채우는 키다:
/// 누르고 있는 Enter가 덮어쓰기의 두 번째 누름이 되거나, Delete가 파일을 이어서 휴지통으로 보내거나
/// (Shift와 함께면 영구 삭제의 확인까지 채우거나) 하지 않게 한다. 글 상자에 포커스가 있으면 Delete는 글자를
/// 지우는 키라 되풀이를 받는다. 다른 키(화살표 등)는 되풀이가 뜻이다.
fn picker_drops_repeat(named: NamedKey, repeat: bool, in_text_box: bool) -> bool {
    repeat
        && match named {
            NamedKey::Enter => true,
            NamedKey::Delete => !in_text_box,
            _ => false,
        }
}

/// 가져온 결과를 알리는 한 줄 — 파일 · 바뀐 수 · 건너뛴 수와 건너뛴 키들(모르는 키 · 받지 못하는 값).
fn import_report(line: Text, file: &std::path::Path, found: &crate::portable::Import) -> String {
    let mut text = tf(
        line,
        &[&file.display(), &found.changed.len(), &found.skipped()],
    );
    if found.skipped() > 0 {
        let keys: Vec<String> = found
            .unknown
            .iter()
            .chain(found.invalid.iter().map(|(key, _)| key))
            // 파일에서 온 글이다 — 무해하게 만들어 싣는다.
            .map(|key| crate::portable::shown(key))
            .collect();
        text.push_str(&tf(Text::ImportedSkipped, &[&keys.join(", ")]));
    }
    text
}

/// 설정 창의 제목(지금 언어로).
fn settings_title() -> String {
    tf(Text::SettingsOf, &[&view::TITLE])
}

/// Dock에 보일 것인가(순수): 끄라고 했어도 트레이 아이콘이 없으면 보인다 — 창을 다시 열 길이 없어지지 않게.
fn dock_visible(wanted: bool, tray_shown: bool) -> bool {
    wanted || !tray_shown
}

/// 처음부터 Dock에 보이며 뜰 것인가(순수): 끄라고 했고 트레이 아이콘을 쓸 때만 Dock 없이 뜬다 — `--no-tray`면
/// 창을 다시 열 길이 Dock뿐이므로 처음부터 숨기지 않는다.
fn dock_at_start(wanted: bool, want_tray: bool) -> bool {
    wanted || !want_tray
}

/// 글 상자에 넘길 편집 키.
#[derive(Debug, PartialEq, Eq)]
enum TextKey {
    Key(nexa_ctl::event::Key),
    Char(char),
}

/// winit의 이름 있는 키를 글 상자의 키로(형제 nexa-sql `input.rs`의 `text_key_of`와 같은 대응).
/// 지우기(Backspace)와 빈칸은 글자로 간다.
fn text_key(named: NamedKey) -> Option<TextKey> {
    use nexa_ctl::event::Key as K;
    Some(match named {
        NamedKey::ArrowLeft => TextKey::Key(K::Left),
        NamedKey::ArrowRight => TextKey::Key(K::Right),
        NamedKey::ArrowUp => TextKey::Key(K::Up),
        NamedKey::ArrowDown => TextKey::Key(K::Down),
        NamedKey::Home => TextKey::Key(K::Home),
        NamedKey::End => TextKey::Key(K::End),
        NamedKey::Delete => TextKey::Key(K::Delete),
        NamedKey::Enter => TextKey::Key(K::Enter),
        NamedKey::Tab => TextKey::Key(K::Tab),
        NamedKey::Backspace => TextKey::Char('\u{8}'),
        NamedKey::Space => TextKey::Char(' '),
        _ => return None,
    })
}

/// 창을 만든다 — 창을 만드는 자리는 여기 하나다(주 창 · 설정 창). Linux에서는 앱 식별자를 주고, Windows에서는
/// 만든 직후 작업 표시줄 우회를 단다.
fn open_window(
    el: &ActiveEventLoop,
    attrs: winit::window::WindowAttributes,
) -> Result<Window, String> {
    // Linux: 창에 앱 식별자를 준다 — 없으면 Dock · 작업 전환기가 창을 어느 프로그램의 것인지 모른다(형제
    // 저장소에서 톱니바퀴 아이콘으로 겪은 것). 로그인 항목의 `.desktop` 이름과 같게 둔다.
    #[cfg(target_os = "linux")]
    let attrs = {
        let attrs =
            winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, APP_ID, APP_ID);
        winit::platform::x11::WindowAttributesExtX11::with_name(attrs, APP_ID, APP_ID)
    };
    let win = el
        .create_window(attrs)
        .map_err(|e| format!("cannot open a window: {e}"))?;
    // Windows: 작업 표시줄이 다시 만들어질 때 창이 영영 멈추는 것을 막는다(아래 `guard_taskbar`).
    if !guard_taskbar(&win) && cfg!(windows) {
        eprintln!("taskbar guard not installed");
    }
    Ok(win)
}

/// 상태를 주기적으로 물어 창에 넘긴다(첫 물음은 바로). 창이 닫혀 받는 쪽이 사라지면 끝난다.
fn refresher(home: PathBuf, proxy: EventLoopProxy<Msg>, epoch: Epoch) {
    std::thread::spawn(move || loop {
        let asked = epoch.load(std::sync::atomic::Ordering::SeqCst);
        let model = crate::load(&home);
        if proxy.send_event(Msg::Model(asked, model)).is_err() {
            break;
        }
        std::thread::sleep(REFRESH);
    });
}

/// 시험용으로 스스로 끝나는 창의 조건(`--frames` · `--hold-secs` · `--settings` — debug 빌드에만).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Trial {
    /// 이만큼 그리고 끝낸다. 없으면 닫을 때까지 돈다.
    pub(crate) frames: Option<u32>,
    /// 다 그린 뒤 끝내기 전에 띄워 둘 시간.
    pub(crate) hold: Duration,
    /// 설정 창을 연 채로 띄운다(그 창이 그려지는지 화면 그림으로 본다).
    pub(crate) settings: bool,
    /// 다 그린 뒤 창을 숨긴 채 띄워 둔다(숨긴 창의 메모리를 잰다).
    pub(crate) then_hide: bool,
}

/// 창을 띄우고 닫힐 때까지 돈다. `trial.frames` = 이만큼 그리고(그 뒤 `hold`만큼 띄워 둔 채) 스스로 끝낸다
/// (시험용 — 한 장도 못 그리면 실패).
pub(crate) fn run(
    home: PathBuf,
    prefs: crate::prefs::Prefs,
    prefs_at: Option<PathBuf>,
    trial: Trial,
    want_tray: bool,
    start_hidden: bool,
) -> Result<(), String> {
    // 언어는 창을 띄울 때만 정한다(`--dump` · `--press`는 언제나 영어).
    crate::i18n::set_lang(crate::i18n::resolve(
        prefs.lang,
        nexa_sys::locale::ui_language().as_deref(),
    ));
    let found = nexa_font::system_ui_font().ok_or("cannot find a system font to draw text with")?;
    let font = Font::from_static(found.data, found.index)
        .map_err(|e| format!("cannot load the system font {}: {e:?}", found.name))?;
    let mut builder = EventLoop::<Msg>::with_user_event();
    // Dock 아이콘을 꺼 두었으면 처음부터 Dock 없이 뜬다(떴다가 사라지며 깜빡이지 않게 — 형제 nexa-clip
    // `tray_cmd.rs`와 같다). 트레이 아이콘이 끝내 오르지 못하면 `sync_dock`이 Dock을 되살린다.
    let dock_at_start = dock_at_start(prefs.dock_icon, want_tray);
    #[cfg(target_os = "macos")]
    if !dock_at_start {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let el = builder
        .build()
        .map_err(|e| format!("cannot start the window system: {e}"))?;
    // 기다리는 동안에는 깨어나지 않는다(이벤트가 올 때만).
    el.set_control_flow(ControlFlow::Wait);
    // 첫 물음도 화면 스레드에서 하지 않는다(답이 늦으면 창이 그만큼 늦게 뜬다).
    let model = Model {
        names: Default::default(),
        home: home.clone(),
        agent: Agent::Loading,
    };
    let epoch = Epoch::default();
    // 설정 파일에서 쓰지 못한 것이 있으면 첫 줄에 알린다(값이 틀렸다 · 읽지 못했다 — 기본값으로 떴다).
    let notice = conf_notice(&prefs.problems);
    let conf_noticed = notice.is_some();
    let pane_flags = PaneFlags::default();
    let (pane_tx, pane_done) = pane_worker(home.clone(), el.create_proxy(), pane_flags.clone());
    let os_asked = (prefs.theme == ThemeMode::System)
        .then(nexa_sys::os_theme::prefers_dark)
        .flatten();
    let mut app = App {
        window: None,
        surface: None,
        ctx: None,
        font,
        // 창이 뜨기 전에는 OS의 밝게/어둡게를 모른다 — 뜨면 맞춘다(`resumed`).
        // Windows는 레지스트리를 바로 읽을 수 있다(≈ µs) — 그 밖의 OS는 창이 뜬 뒤에 안다(`resumed`).
        theme: theme_for(prefs.theme, os_asked),
        theme_mode: prefs.theme,
        os_dark: os_asked,
        win_dark: None,
        os_asked,
        os_asking: false,
        theme_next: Instant::now(),
        theme_watch: crate::ostheme::Watch::default(),
        scale: 1.0,
        home: home.clone(),
        proxy: el.create_proxy(),
        epoch: Epoch::clone(&epoch),
        shown: 0,
        rows: compose(&model, notice.as_ref()),
        model,
        notice,
        add_failed: None,
        conf_noticed,
        controls: {
            apply_scrollbars(&prefs);
            let mut controls = view::Controls::with_confirm_ms(prefs.confirm_ms);
            controls.set_copy_timing(prefs.copy_ms, prefs.flash_hold_ms, prefs.flash_ms);
            controls.set_flash_shape(prefs.flash_shape);
            controls
        },
        settings: SettingsView::new(
            &prefs,
            Sys {
                lang: crate::i18n::resolve(
                    crate::prefs::LangMode::System,
                    nexa_sys::locale::ui_language().as_deref(),
                ),
                dark: Some(false),
            },
        ),
        settings_btn: Button::new(crate::i18n::t(Text::Settings)),
        want_settings: false,
        trial_settings: trial.settings,
        set_cursor: (0, 0),
        set_resizing: false,
        picker: None,
        json_watch: None,
        mods: winit::keyboard::ModifiersState::empty(),
        // 숨긴 채 떴으면 그렇게 적어 둔다 — 아이콘이 오르지 못했을 때 `sync_dock`이 되살릴 수 있게.
        dock_shown: (cfg!(target_os = "macos") && !dock_at_start).then_some(false),
        set_win: None,
        pane_tx: Some(pane_tx),
        pane_done: Some(pane_done),
        pane_flags,
        pane_seq: 0,
        pane_values: None,
        await_pane: trial.settings,
        prefs,
        prefs_at,
        cursor: (0, 0),
        scroll: view::Scroll::default(),
        frames_left: trial.frames,
        loaded: false,
        hold: trial.hold,
        then_hide: trial.then_hide,
        veiled: false,
        hold_until: None,
        error: None,
        want_tray,
        start_hidden,
        hidden_since: None,
        tray: None,
        tray_shown: None,
        icon_shown: None,
        alpha: crate::alpha::Focus::default(),
    };
    // 뜰 때 한 번 미리 읽어 둔다(뒤에서) — 설정 화면을 처음 열 때 스위치가 기본값으로 잠깐 보이지 않게.
    // 열 때마다 다시 묻는다(`input`). 로그인 때 숨겨서 뜨는 창은 건너뛴다 — 보지도 않을 것을 읽으려고
    // 로그인 직후에 자식 프로세스 여럿을 띄우지 않는다(열 때 읽는다).
    if !start_hidden || trial.settings {
        app.ask_pane(PaneJob::Read);
    }
    refresher(home, el.create_proxy(), epoch);
    let ran = el.run_app(&mut app);
    // 끝내기 전에 아이콘을 지운다(안 지우면 Windows 알림 영역에 죽은 아이콘이 남는다).
    if let Some(tray) = app.tray.take() {
        tray.remove();
    }
    ran.map_err(|e| format!("the window system stopped: {e}"))?;
    app.error.map_or(Ok(()), Err)
}

/// winit 0.30.13은 작업 표시줄이 다시 만들어질 때(RDP 재접속 · 탐색기 재시작) 창 상태 잠금을 쥔 채 셸을 기다리다
/// 스스로 교착해 창이 영영 "응답 없음"이 된다(형제 저장소 nexa-dir3 docs/27 · nexa-beep에서 겪고 확정한 것).
/// 형제 `nexa-ui`의 우회를 창에 단다 — OS 호출은 그쪽에 있다. 이 창은 `skip_taskbar`를 쓰지 않으므로 동작 차이가 없다.
/// Windows 밖에서는 `false`. winit을 그 결함이 고쳐진 판으로 올리면 지운다.
fn guard_taskbar(win: &Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match win.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => nexa_sys::taskbar_guard::install(handle.hwnd.get()),
        _ => false,
    }
}

/// 스크롤 막대의 표시 방식을 형제 nexa-ui에 알린다(`ui.scrollbars` · `ui.scrollbar_hide_ms` — 프로세스 전역 한 곳 ·
/// 0 = 숨기지 않는다 · 형제 nexa-sql의 `apply_scrollbars`와 같다).
fn apply_scrollbars(prefs: &crate::prefs::Prefs) {
    nexa_ctl::controls::scroll::set_hide_delay_ms(if prefs.scrollbars_always {
        0
    } else {
        prefs.scrollbar_hide_ms
    });
}

/// 가져올 값을 견줄 상대 — **파일에 적힌 설정**이다. 창이 쥔 값(`now`)은 저장에 실패해도 새 값이어서
/// (화면에는 반영한다), 그것과 견주면 다시 들일 때 "달라진 것 없음"이 되어 끝내 파일에 들어가지 않는다.
/// 설정 파일의 자리가 없는 창(시험)은 지금 값을 쓴다.
fn disk_prefs(
    at: Option<&std::path::Path>,
    now: &crate::prefs::Prefs,
) -> Result<crate::prefs::Prefs, String> {
    match at {
        Some(path) => {
            crate::prefs::Prefs::read(path).map_err(|e| format!("{}: {e}", path.display()))
        }
        None => Ok(now.clone()),
    }
}

/// ⌘ / Ctrl과 함께 누른 글자 — 논리 키가 ASCII 알파벳이면 그것, 아니면 물리 키(한글 자판에서는 논리 키가
/// "ㅊ" 같은 자모로 온다 · 형제 nexa-sql `input.rs`의 `shortcut_letter_of`와 같은 판정).
fn shortcut_letter(logical: &Key, physical: winit::keyboard::PhysicalKey) -> Option<char> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    if let Key::Character(text) = logical {
        if let Some(c) = text.chars().next().filter(char::is_ascii_alphabetic) {
            return Some(c.to_ascii_lowercase());
        }
    }
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    // 설정 창이 쓰는 글자만.
    Some(match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyC => 'c',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyZ => 'z',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_shortcut_is_read_from_the_physical_key_when_the_layout_gives_no_ascii_letter() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        let code = |c| PhysicalKey::Code(c);
        // 영문 자판: 논리 키 그대로(대문자도).
        assert_eq!(
            shortcut_letter(&Key::Character("V".into()), code(KeyCode::KeyV)),
            Some('v')
        );
        // 한글 자판: ⌘C가 "ㅊ"으로 온다 — 물리 키로 읽는다.
        assert_eq!(
            shortcut_letter(&Key::Character("ㅊ".into()), code(KeyCode::KeyC)),
            Some('c')
        );
        // 설정 창이 쓰지 않는 글자는 단축키가 아니다.
        assert_eq!(
            shortcut_letter(&Key::Character("ㅂ".into()), code(KeyCode::KeyQ)),
            None
        );
    }

    use super::*;

    /// 창을 만드는 자리는 하나(`open_window` — 주 창과 설정 창이 함께 쓴다)이고 그 뒤에 작업 표시줄 우회를 단다 —
    /// 창을 만드는 자리가 늘면 우회를 빠뜨린 창이 Windows에서 멈출 수 있다. `skip_taskbar`를 쓰면 우회가 그 일까지
    /// 건너뛰므로 함께 쓰지 않는다.
    #[test]
    fn the_only_window_gets_the_taskbar_guard_right_after_it_is_made() {
        let source = include_str!("window.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        let make = concat!(".create_", "window(");
        let guard = concat!("guard_", "taskbar(&win)");
        assert_eq!(code.matches(make).count(), 1, "one place makes a window");
        let made = code.find(make).unwrap_or_default();
        let guarded = code.find(guard).unwrap_or_default();
        assert!(guarded > made, "the guard follows the window");
        assert!(guarded - made < 400, "and nothing comes between");
        assert!(!code.contains(concat!("with_skip_", "taskbar(")));
        // 두 창 모두 그 자리를 거친다.
        assert_eq!(
            code.matches(concat!("open_", "window(el, attrs)")).count(),
            2
        );
    }

    /// 설정 화면의 답: 읽기만 한 답은 적혀 있던 글을 건드리지 않고, 켜고 끈 답은 결과를 적는다(실패가 이긴다).
    #[test]
    fn a_failed_copy_points_at_the_command_line_only_when_no_tool_was_found() {
        use std::io::{Error, ErrorKind};
        let none = copy_failure(&Error::new(ErrorKind::NotFound, "no clipboard tool"));
        assert!(none.contains("no clipboard tool") && none.contains("nexa-link id"));
        let other = copy_failure(&Error::other("the tool failed"));
        assert!(other.contains("the tool failed") && !other.contains("nexa-link id"));
    }

    #[test]
    fn a_pane_answer_writes_notes_on_the_cards_it_switched() {
        use crate::registry::Id;
        use nlink_plat::login::Item;
        let answer = |logins, relay| PaneAnswer {
            values: Os::default(),
            logins,
            relay,
        };
        // 켜고 끈 일이 없었으면 적을 것이 없다(적혀 있던 것을 둔다).
        assert!(pane_notes(&answer(Vec::new(), None)).is_empty());
        // 잘 됐으면 그 카드의 알림을 지운다 · 알릴 것이 있으면 적는다 · 못 했으면 까닭을 빨갛게.
        assert_eq!(
            pane_notes(&answer(vec![(Item::Window, Ok(None))], None)),
            [(Id::LoginWindow, None)]
        );
        let notes = pane_notes(&answer(
            vec![
                (Item::Window, Ok(Some("n".to_owned()))),
                (Item::Agent, Err("why".to_owned())),
            ],
            None,
        ));
        assert_eq!(
            notes[0],
            (Id::LoginWindow, Some(("n".to_owned(), CardTone::Info)))
        );
        assert_eq!(notes[1].0, Id::LoginAgent);
        let (why, tone) = notes[1].1.clone().expect("a reason");
        assert!(why.contains("why") && tone == CardTone::Bad);
        // 릴레이: 결과는 릴레이 카드에.
        let notes = pane_notes(&answer(Vec::new(), Some(Err("no".to_owned()))));
        assert!(
            matches!(&notes[..], [(Id::Relay, Some((why, CardTone::Bad)))] if why.contains("no"))
        );
        assert_eq!(
            pane_notes(&answer(Vec::new(), Some(Ok("restart".to_owned())))),
            [(Id::Relay, Some(("restart".to_owned(), CardTone::Ok)))]
        );
    }

    #[test]
    fn a_successful_add_takes_back_only_the_failure_line_an_add_left() {
        let ok: Result<String, String> = Ok("allowed rdp for x".into());
        let bad: Result<String, String> = Err("not added: why".into());
        // 실패는 줄을 올리고 기억한다.
        let (row, kept) = notice_after_add(None, None, &bad);
        assert_eq!(row, Some(Row::new(Tone::Bad, "not added: why")));
        assert_eq!(kept.as_deref(), Some("not added: why"));
        // 이어서 성공하면 그 줄을 거둔다.
        assert_eq!(notice_after_add(row, kept.clone(), &ok), (None, None));
        // 그새 다른 동작의 결과가 올라와 있으면 둔다(기억은 지운다).
        let other = Some(notice("Revoke", Err("refused".to_owned())));
        assert_eq!(
            notice_after_add(other.clone(), kept, &ok),
            (other.clone(), None)
        );
        // 더하기가 실패한 적이 없으면 성공이 아무 줄도 건드리지 않는다.
        assert_eq!(notice_after_add(other.clone(), None, &ok), (other, None));
        assert_eq!(notice_after_add(None, None, &ok), (None, None));
    }

    #[test]
    fn the_dock_icon_hides_only_while_the_tray_icon_is_there() {
        // 켜 두면 늘 보인다 · 꺼도 트레이 아이콘이 없으면 보인다(창을 다시 열 길이 없어지지 않게).
        assert!(dock_visible(true, true) && dock_visible(true, false));
        assert!(dock_visible(false, false));
        assert!(!dock_visible(false, true));
        // 처음부터 Dock 없이 뜨는 것은 끄라고 했고 트레이를 쓸 때뿐이다(조건마다 결과를 혼자 바꾸는 쌍).
        assert!(!dock_at_start(false, true));
        assert!(dock_at_start(true, true), "the Dock icon is wanted");
        assert!(
            dock_at_start(false, false),
            "--no-tray: the Dock is the only way back"
        );
        // 숨긴 채 떴는데 아이콘이 오르지 못하면 되살린다: 적어 둔 값(숨김)과 바라는 값(보임)이 다르다.
        assert_ne!(Some(dock_visible(false, false)), Some(false));
        let src = include_str!("window.rs").replace("\r\n", "\n");
        assert!(src.contains("builder.with_activation_policy(ActivationPolicy::Accessory)"));
        // Dock 아이콘을 누르면 트레이 아이콘을 누른 것과 같은 길로 창이 되살아난다(아이콘이 오른 뒤에만 건다).
        let hook = src
            .find("nexa_tray::on_dock_reopen(move ||")
            .expect("the Dock hook");
        let shown = src
            .find("self.tray_shown = Some(content);")
            .expect("tray is up");
        assert!(
            shown < hook && hook - shown < 600,
            "hooked right after the tray icon is up"
        );
        assert!(src[hook..].contains("Msg::Tray(nexa_tray::TrayEvent::Activate)"));
        assert!(src.contains("Activate | Item(crate::tray::OPEN) => self.raise_main()"));
        assert!(src.contains(
            "dock_shown: (cfg!(target_os = \"macos\") && !dock_at_start).then_some(false)"
        ));
    }

    #[test]
    fn named_keys_go_to_the_text_box_as_edit_keys_or_characters() {
        use nexa_ctl::event::Key as K;
        assert_eq!(text_key(NamedKey::ArrowLeft), Some(TextKey::Key(K::Left)));
        assert_eq!(text_key(NamedKey::End), Some(TextKey::Key(K::End)));
        assert_eq!(text_key(NamedKey::Delete), Some(TextKey::Key(K::Delete)));
        assert_eq!(text_key(NamedKey::Enter), Some(TextKey::Key(K::Enter)));
        // 지우기와 빈칸은 글자로 간다.
        assert_eq!(text_key(NamedKey::Backspace), Some(TextKey::Char('\u{8}')));
        assert_eq!(text_key(NamedKey::Space), Some(TextKey::Char(' ')));
        assert_eq!(text_key(NamedKey::F5), None);
        assert_eq!(text_key(NamedKey::Shift), None);
    }

    #[test]
    fn held_enter_and_delete_do_not_reach_the_picker_as_repeated_presses() {
        // 처음 누름은 언제나 간다.
        for named in [NamedKey::Enter, NamedKey::Delete, NamedKey::ArrowDown] {
            for in_text_box in [false, true] {
                assert!(!picker_drops_repeat(named, false, in_text_box), "{named:?}");
            }
        }
        // 되풀이: Enter는 어디서든 버린다(덮어쓰기의 두 번째 누름 · 폴더로 연달아 들어가기).
        assert!(picker_drops_repeat(NamedKey::Enter, true, false));
        assert!(picker_drops_repeat(NamedKey::Enter, true, true));
        // Delete는 파일 목록에서는 버리고(휴지통 · 영구 삭제의 확인), 글 상자에서는 글자를 지우게 둔다.
        assert!(picker_drops_repeat(NamedKey::Delete, true, false));
        assert!(!picker_drops_repeat(NamedKey::Delete, true, true));
        // 그 밖의 키는 되풀이가 뜻이다.
        for named in [NamedKey::ArrowDown, NamedKey::Backspace, NamedKey::Tab] {
            assert!(!picker_drops_repeat(named, true, false), "{named:?}");
        }
        // 선택기의 키가 가는 길이 이 판정을 거친다(빠지면 되풀이가 그대로 간다).
        // Windows의 체크아웃은 줄 끝이 CRLF다 — 함수의 끝을 찾기 전에 맞춘다.
        let source = include_str!("window.rs").replace("\r\n", "\n");
        let at = source.find("fn picker_key(").expect("picker_key");
        let body = &source[at..at + source[at..].find("\n    }\n").expect("end")];
        let guard = body.find("picker_drops_repeat(").expect("guard");
        let feed = body.find("text_key(*named)").expect("feed");
        assert!(guard < feed);
    }

    #[test]
    fn an_import_that_could_not_be_saved_is_reported_as_a_failure() {
        let prefs = crate::prefs::Prefs::default();
        let file = std::path::Path::new("in.json");
        let found = crate::portable::read_json(&prefs, r#"{"ui":{"theme":"dark"}}"#).expect("read");
        assert_eq!(
            import_status(file, &found, None),
            ("Imported in.json: 1 changed, 0 skipped".to_owned(), true)
        );
        let (text, ok) = import_status(file, &found, Some("cannot save x/ui.conf: denied"));
        assert!(!ok);
        assert_eq!(text, "Not saved: cannot save x/ui.conf: denied");
        // 건너뛴 키에 든 제어 문자는 상태 줄에 글자 그대로 나가지 않는다.
        let found =
            crate::portable::read_json(&prefs, "{\"ui\": {\"\\u001b[31mx\": 1}}").expect("read");
        let (text, _) = import_status(file, &found, None);
        assert!(
            text.contains("1 skipped") && !text.chars().any(char::is_control),
            "{text:?}"
        );
    }

    #[test]
    fn the_import_report_counts_what_changed_and_names_what_was_skipped() {
        let prefs = crate::prefs::Prefs::default();
        let file = std::path::Path::new("in.json");
        let found = crate::portable::read_json(&prefs, r#"{"ui":{"theme":"dark"}}"#).expect("read");
        assert_eq!(
            import_report(Text::Imported, file, &found),
            "Imported in.json: 1 changed, 0 skipped"
        );
        let found = crate::portable::read_json(
            &prefs,
            r#"{"ui":{"theme":"dark","nope":1,"confirm_ms":3}}"#,
        )
        .expect("read");
        assert_eq!(
            import_report(Text::Imported, file, &found),
            "Imported in.json: 1 changed, 2 skipped (skipped: ui.nope, ui.confirm_ms)"
        );
    }

    #[test]
    fn the_settings_file_notice_names_the_first_problem_and_counts_the_rest() {
        assert!(conf_notice(&[]).is_none());
        let one = conf_notice(&["a".to_owned()]).expect("row");
        assert_eq!(one.text, "ui.conf - not used: a");
        let three = conf_notice(&["a".to_owned(), "b".to_owned(), "c".to_owned()]).expect("row");
        assert_eq!(three.text, "ui.conf - not used: a (and 2 more)");
    }

    #[test]
    fn a_hidden_start_opens_the_window_when_the_icon_never_shows() {
        let (soon, late) = (Duration::from_secs(2), HIDDEN_START_GRACE);
        assert_eq!(hidden_start_check(soon, false), HiddenStart::Wait);
        assert_eq!(hidden_start_check(soon, true), HiddenStart::Settled);
        assert_eq!(hidden_start_check(late, true), HiddenStart::Settled);
        assert_eq!(hidden_start_check(late, false), HiddenStart::Reveal);
    }

    #[test]
    fn the_theme_follows_the_setting_and_then_the_os() {
        assert!(theme_for(ThemeMode::Dark, Some(false)).is_dark);
        assert!(!theme_for(ThemeMode::Light, Some(true)).is_dark);
        assert!(!theme_for(ThemeMode::System, Some(false)).is_dark);
        assert!(theme_for(ThemeMode::System, Some(true)).is_dark);
        // OS가 알려 주지 않으면(일부 Linux) 지금까지처럼 어둡게.
        assert!(theme_for(ThemeMode::System, None).is_dark);
    }

    #[test]
    fn closing_hides_only_when_a_tray_icon_can_bring_the_window_back() {
        // MC/DC: 세 조건이 각각 결과를 뒤집는다.
        assert!(close_hides(true, false, true));
        assert!(!close_hides(false, false, true), "no icon: closing quits");
        assert!(
            !close_hides(true, true, true),
            "a self-ending test window quits"
        );
        assert!(
            !close_hides(true, false, false),
            "ui.close_to_tray=off: closing quits"
        );
    }

    /// 일이 끝나기 전에 묻기 시작한 답은 늦게 와도 화면에 오르지 않는다 · 같은 차례의 답은 계속 오른다.
    #[test]
    fn answers_asked_before_the_last_action_are_dropped() {
        assert!(fresh(0, 0));
        assert!(fresh(1, 1) && fresh(1, 2));
        assert!(!fresh(1, 0) && !fresh(3, 2));
    }

    #[test]
    fn the_result_of_the_last_action_is_shown_above_the_status() {
        let model = Model {
            names: Default::default(),
            home: "/home".into(),
            agent: Agent::Loading,
        };
        assert_eq!(compose(&model, None), model.rows());
        let done = notice("Stop", Ok("the agent is stopping".to_owned()));
        let rows = compose(&model, Some(&done));
        assert_eq!(rows.len(), model.rows().len() + 1);
        assert_eq!(
            rows[0],
            Row::new(Tone::Good, "Last action - Stop: the agent is stopping")
        );
        assert_eq!(rows[1..], model.rows());
        let failed = notice("Revoke", Err("could not reach the agent: gone".to_owned()));
        assert_eq!(failed.tone, Tone::Bad);
        assert_eq!(
            failed.text,
            "Last action - Revoke: could not reach the agent: gone"
        );
    }
}
