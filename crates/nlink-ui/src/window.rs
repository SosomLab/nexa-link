//! 창 껍질 — winit 창 + softbuffer 버퍼에 `view::paint`를 올리고, 마우스 입력을 `view::Controls`에 넘긴다.
//! 제어 통로 호출(상태 묻기 · 버튼의 요청)은 기다림이 있어 화면 스레드에서 부르지 않는다 — 따로 도는
//! 스레드가 하고 결과를 이벤트로 넘긴다.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nexa_ctl::event::InputEvent;
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::Theme;
use nexa_gfx::{Font, Surface};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::i18n::{tf, Msg as Text};
use crate::model::{Action, Agent, Model, Row, Tone};
use crate::prefs::ThemeMode;
use crate::settings::Pane;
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
    /// 트레이 아이콘에서 온 것(아이콘 누름 · 메뉴).
    Tray(nexa_tray::TrayEvent),
    /// 설정 화면이 시킨 일의 답과, 시킬 때의 차례.
    Pane(u64, PaneAnswer),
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
    /// 공용 릴레이 스위치를 켜거나 끈다.
    Relay(bool),
}

/// 일을 마친 뒤 OS에서 읽은 값 — 스위치는 된 대로 보인다(못 했으면 제자리로 돌아간다).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PaneValues {
    /// 에이전트 · 창의 로그인 항목(에이전트 쪽 `None` = 스위치를 보이지 않는다).
    logins: (Option<bool>, bool),
    /// 로그인 항목이 이제 없는 프로그램을 가리킨다.
    login_lost: bool,
    /// 시스템 서비스가 등록돼 있는가(`None` = 알 수 없어 그 구역을 그리지 않는다 — 틀린 상태를 보이지 않는다).
    service: Option<bool>,
    /// 공용 릴레이 스위치(`None` = 읽지 못해 보이지 않는다).
    relay: Option<bool>,
}

/// 일꾼의 답: 읽은 값과, 켜고 끈 일이 있었으면 그 결과(글은 화면 스레드가 지금 언어로 만든다).
#[derive(Debug)]
pub(crate) struct PaneAnswer {
    values: PaneValues,
    logins: Vec<Result<Option<String>, String>>,
    relay: Option<Result<String, String>>,
}

/// 답에서 설정 화면 아래에 적을 것(문제 · 알림)을 고른다. 켜고 끈 일이 없었으면 `None` — 적혀 있던 것을 둔다.
fn pane_notes(answer: &PaneAnswer) -> Option<(Option<String>, Option<String>)> {
    if answer.logins.is_empty() && answer.relay.is_none() {
        return None;
    }
    let (mut problem, mut remark) = (None, None);
    for done in &answer.logins {
        match done {
            Ok(None) => {}
            Ok(Some(note)) => remark = Some(note.clone()),
            Err(why) => problem = Some(tf(Text::LoginNotChanged, &[why])),
        }
    }
    match &answer.relay {
        None => {}
        Some(Ok(note)) => remark = Some(note.clone()),
        Some(Err(why)) => problem = Some(tf(Text::RelayNotChanged, &[why])),
    }
    Some((problem, remark))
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
                        .map(|(item, on)| crate::set_login(item, on, &home))
                        .collect();
                }
                PaneJob::Relay(on) => relay = Some(crate::set_public_relay(&home, on)),
            }
            if switching {
                flags.switching.fetch_sub(1, SeqCst);
            }
            // 끝내는 중이면 읽지 않는다(이벤트 루프는 아직 살아 있어 보내기는 성공한다 — 표시로 가린다).
            if !listening || flags.closing.load(SeqCst) {
                continue;
            }
            let values = PaneValues {
                logins: crate::logins(),
                login_lost: crate::login_lost(),
                service: nlink_plat::service::state(nlink_plat::platform::OS_KIND).ok(),
                relay: crate::relay_state(&home).map(|s| s.on),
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
fn close_hides(tray_shown: bool, self_ending: bool) -> bool {
    tray_shown && !self_ending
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

/// 쓸 테마: 설정이 정했으면 그것, `System`이면 OS의 것(모르면 어둡게 — 지금까지의 모습).
fn theme_for(mode: ThemeMode, os: Option<winit::window::Theme>) -> Theme {
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => os != Some(winit::window::Theme::Light),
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

/// 시킨 일의 결과를 한 줄로.
fn notice(label: &str, result: Result<String, String>) -> Row {
    match result {
        Ok(what) => Row::new(Tone::Good, tf(Text::LastAction, &[&label, &what])),
        Err(why) => Row::new(Tone::Bad, tf(Text::LastAction, &[&label, &why])),
    }
}

struct App {
    window: Option<Rc<Window>>,
    // 필드는 적힌 순서대로 버려진다 — 그리는 면(surface)을 그것이 기대는 ctx보다 먼저 버리려고 앞에 둔다.
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    ctx: Option<softbuffer::Context<Rc<Window>>>,
    font: Font,
    theme: Theme,
    /// 설정의 테마 고르기(`ui.theme`) — `System`이면 OS가 바뀔 때 따라 바꾼다.
    theme_mode: ThemeMode,
    /// 창의 설정과 그것을 저장할 자리(없으면 저장하지 못한다) · 설정 화면.
    prefs: crate::prefs::Prefs,
    prefs_at: Option<PathBuf>,
    pane: Pane,
    /// 설정 화면에 맞추려고 마지막으로 청한 창 높이(px · 0 = 청한 적 없음).
    pane_asked: i32,
    /// 마지막으로 그린 설정 화면이 바란 높이와 그때의 창 높이(px · 시험용 — 끝날 때 잘렸는지 적는다).
    pane_fit: Option<(i32, i32)>,
    /// 처음 창 높이(`--height` · 시험용 — 낮게 띄워 창이 스스로 커지는지 본다).
    start_height: Option<u32>,
    /// 설정 화면의 일꾼에게 일을 보내는 곳 · 마지막으로 보낸 차례 · 마지막으로 받은 값(화면을 다시 만들 때
    /// OS에 또 묻지 않고 이것을 올린다).
    pane_tx: Option<std::sync::mpsc::Sender<(u64, PaneJob)>>,
    /// 일꾼이 끝났다고 알리는 곳 · 일꾼과 나눠 보는 표시.
    pane_done: Option<std::sync::mpsc::Receiver<()>>,
    pane_flags: PaneFlags,
    pane_seq: u64,
    pane_values: Option<PaneValues>,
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
            .with_inner_size(winit::dpi::LogicalSize::new(
                640.0,
                self.start_height.map_or(560.0, f64::from),
            ))
            // 로그인할 때 띄운 창(`--hidden`)은 트레이 아이콘만 보인다 — 아이콘을 쓰지 않으면 그대로 연다.
            .with_visible(!win_starts_hidden)
            // 밝게/어둡게를 골랐으면 제목 막대도 그렇게(`None` = OS를 따른다).
            .with_theme(match self.theme_mode {
                ThemeMode::System => None,
                ThemeMode::Light => Some(winit::window::Theme::Light),
                ThemeMode::Dark => Some(winit::window::Theme::Dark),
            });
        // Linux: 창에 앱 식별자를 준다 — 없으면 Dock · 작업 전환기가 창을 어느 프로그램의 것인지 모른다(형제
        // 저장소에서 톱니바퀴 아이콘으로 겪은 것). 로그인 항목의 `.desktop` 이름과 같게 둔다.
        #[cfg(target_os = "linux")]
        let attrs = {
            let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(
                attrs, APP_ID, APP_ID,
            );
            winit::platform::x11::WindowAttributesExtX11::with_name(attrs, APP_ID, APP_ID)
        };
        let win = match el.create_window(attrs) {
            Ok(win) => win,
            Err(e) => return self.fail(el, format!("cannot open a window: {e}")),
        };
        // Windows: 작업 표시줄이 다시 만들어질 때 창이 영영 멈추는 것을 막는다(아래 `guard_taskbar`).
        if !guard_taskbar(&win) && cfg!(windows) {
            eprintln!("taskbar guard not installed");
        }
        self.theme = theme_for(self.theme_mode, win.theme());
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
        if !self.veiled {
            if let Err(why) = self.take_surface() {
                return self.fail(el, why);
            }
        }
        self.request_redraw();
        self.sync_icon();
        self.start_tray();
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
                if !self.loaded {
                    self.loaded = true;
                    self.request_redraw();
                }
            }
            Msg::Tray(ev) => return self.on_tray(el, ev),
            Msg::Pane(seq, answer) => {
                // 켜고 끈 일의 결과는 늘 적는다. 값은 마지막으로 시킨 일의 답만 올린다 — 그 뒤에 사용자가 또
                // 바꿨으면 이 답은 옛 모습이다(뒤따라오는 답이 맞춘다).
                if let Some((problem, remark)) = pane_notes(&answer) {
                    self.pane.set_problem(problem);
                    self.pane.set_remark(remark);
                }
                if seq == self.pane_seq {
                    self.pane_values = Some(answer.values);
                    self.fill_pane();
                    self.await_pane = false;
                }
                self.request_redraw();
                return;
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
        let moved = self.controls.tick(now) | self.pane.tick(view::clock_ms(now));
        if moved {
            self.request_redraw();
        }
        el.set_control_flow(if self.controls.waiting() || self.pane.animating() {
            ControlFlow::WaitUntil(now + GAUGE_TICK)
        } else {
            ControlFlow::Wait
        });
        self.check_hold(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.close(el),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.scale = scale_factor as f32;
                }
                self.request_redraw();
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
                // 설정 화면이 떠 있으면 그것부터 닫고, 확인을 기다리는 버튼이 있으면 그것을 물린다 · 없으면 창을 닫는다.
                if self.pane.close() || self.controls.disarm() {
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
                if self.pane.is_open() {
                    // 설정 화면은 창이 모니터보다 길어지지 못해 잘렸을 때만 밀린다(줄 높이 어림 = 20 논리 픽셀).
                    #[allow(clippy::cast_possible_truncation)]
                    let dy = (lines * 20.0 * f64::from(self.scale)).round() as i32;
                    if self.pane.wheel(dy) {
                        self.request_redraw();
                    }
                } else if self.scroll.wheel(lines) {
                    // 굴리면 버튼의 자리가 바뀐다 — 확인을 기다리던 것은 물린다.
                    self.controls.disarm();
                    self.request_redraw();
                }
            }
            // 창을 떠나면 확인을 물린다(돌아와서 한 번 누른 것이 동작하지 않게).
            WindowEvent::Focused(false) => {
                if self.controls.disarm() {
                    self.request_redraw();
                }
            }
            // 크기가 바뀌면 버퍼가 새로 잡힌다 — OS가 다시 그리라고 하지 않는 곳에서도 그린다.
            WindowEvent::ThemeChanged(os) => {
                self.theme = theme_for(self.theme_mode, Some(os));
                self.request_redraw();
            }
            WindowEvent::Resized(_) => self.request_redraw(),
            WindowEvent::RedrawRequested => match self.paint() {
                Err(why) if self.frames_left.is_some() => self.fail(el, why),
                // 평소에는 한 장을 못 그려도 다음 장을 기다린다(창을 줄여 넓이가 0인 때 등).
                Err(_) => {}
                Ok(()) => {
                    let ready = self.loaded && !self.await_pane;
                    if let (Some(left @ 1..), true) = (&mut self.frames_left, ready) {
                        *left -= 1;
                        if *left == 0 {
                            // 시험 스크립트가 이 줄을 보고 화면을 찍는다. 띄워 두는 동안에도 이벤트 루프는 돈다
                            // (멈춰 있으면 창을 찍는 쪽이 답을 못 받고, 마지막 장이 화면에 오르지 않는 OS도 있다)
                            // — 끝은 `about_to_wait`가 본다.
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
                                eprintln!(
                                    "window hidden after {drawn} of {HIDE_ROUNDS} rounds drawn"
                                );
                            }
                        } else {
                            self.request_redraw();
                        }
                    }
                }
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
            // 설정 화면을 연 시험이면 마지막 그림에서 그것이 창 안에 다 들어갔는지 적는다(스크립트가 본다).
            match self.pane_fit {
                Some((needed, height)) if needed > height => {
                    eprintln!("settings pane cut (needs {needed}, the window has {height})");
                }
                Some((needed, height)) => {
                    eprintln!("settings pane fits (needs {needed}, the window has {height})");
                }
                None => {}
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
            Activate | Item(crate::tray::OPEN) => {
                self.unveil();
                if let Some(w) = &self.window {
                    w.set_visible(true);
                    w.set_minimized(false);
                    w.focus_window();
                    w.request_redraw();
                }
            }
            Item(crate::tray::QUIT) => el.exit(),
            Item(_) => {}
        }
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
        }
    }

    fn reveal(&mut self) {
        self.unveil();
        if let Some(w) = &self.window {
            w.set_visible(true);
            w.request_redraw();
        }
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
        if close_hides(shown, self.frames_left.is_some()) {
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
        let did = self.pane.on_event(ev);
        if did.opened {
            // 열 때마다 OS에 다시 묻는다(밖에서 켜고 껐을 수 있다 — 평소에는 묻지 않는다). 답이 오기 전에는
            // 지난번에 받은 값을 보인다.
            self.fill_pane();
            self.ask_pane(PaneJob::Read);
        }
        if did.redraw {
            // 설정 화면을 여닫으면 확인을 기다리던 버튼은 물린다.
            self.controls.disarm();
            if self.pane.is_open() {
                // 가려지는 버튼은 마우스가 떠난 것으로 친다(입력을 못 받는 동안 밝은 채 남지 않게).
                self.controls
                    .on_event(&InputEvent::MouseMove { x: -1, y: -1 }, Instant::now());
            }
            self.request_redraw();
        }
        if !did.changes.is_empty() {
            self.apply(&did.changes);
        }
        // 켜고 끄는 일은 일꾼이 한다 — 답이 오면 된 대로 다시 보인다(못 했으면 스위치가 제자리로 돌아간다).
        if !did.logins.is_empty() {
            self.ask_pane(PaneJob::Logins(did.logins));
            self.request_redraw();
        }
        if let Some(on) = did.relay {
            self.ask_pane(PaneJob::Relay(on));
            self.request_redraw();
        }
        if self.pane.is_open() {
            // 설정 화면이 떠 있는 동안 상태 화면의 버튼은 보이지 않는다 — 누름을 넘기지 않는다.
            return;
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

    /// 마지막으로 받은 값을 설정 화면에 올린다(로그인 항목 · 시스템 서비스 · 공용 릴레이). 받은 적이 없으면
    /// 그대로 둔다 — 그 구역들은 답이 올 때까지 보이지 않는다.
    fn fill_pane(&mut self) {
        if let Some(values) = self.pane_values {
            self.pane.set_logins(values.logins.0, values.logins.1);
            self.pane.set_login_lost(values.login_lost);
            self.pane.set_service(values.service);
            self.pane.set_relay(values.relay);
        }
    }

    /// 설정 화면에서 고른 것을 반영하고 저장한다.
    fn apply(&mut self, changes: &[crate::settings::Change]) {
        let pairs: Vec<(&str, &str)> = changes.iter().map(|(k, v)| (*k, v.as_str())).collect();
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
        let os = self.window.as_ref().and_then(|w| {
            w.set_theme(match self.theme_mode {
                ThemeMode::System => None,
                ThemeMode::Light => Some(winit::window::Theme::Light),
                ThemeMode::Dark => Some(winit::window::Theme::Dark),
            });
            w.theme()
        });
        self.theme = theme_for(self.theme_mode, os);
        crate::i18n::set_lang(crate::i18n::resolve(
            self.prefs.lang,
            nexa_sys::locale::ui_language().as_deref(),
        ));
        // 글이 바뀌었을 수 있다 — 버튼과 설정 화면을 새 언어로 다시 만든다.
        self.controls = view::Controls::with_confirm_ms(self.prefs.confirm_ms);
        self.controls.set_copy_timing(
            self.prefs.copy_ms,
            self.prefs.flash_hold_ms,
            self.prefs.flash_ms,
        );
        // 민 자리는 넘겨준다 — 민 채로 테마 · 언어를 골라도 화면이 맨 위로 튀지 않게.
        let scrolled = self.pane.scrolled();
        self.pane = Pane::new(&self.prefs, self.pane.is_open());
        self.pane.set_scrolled(scrolled);
        // OS에 다시 묻지 않는다(테마 · 언어를 고를 때마다 자식 프로세스 셋을 기다리던 것) — 받은 값을 올린다.
        self.fill_pane();
        // 언어를 바꾼 뒤의 글로 적는다. 다음 저장이 되면 사라진다(새 Pane에는 없다).
        self.pane
            .set_problem(problem.map(|why| tf(Text::SettingsNotSaved, &[&why])));
        self.rows = compose(&self.model, self.notice.as_ref());
        self.controls.sync(&self.rows, Instant::now());
        self.sync_tray();
        self.request_redraw();
    }

    /// 동작을 따로 도는 스레드에서 시키고, 결과와 그 뒤의 상태를 화면 스레드로 넘긴다.
    fn start(&self, action: Action) {
        let (home, proxy) = (self.home.clone(), self.proxy.clone());
        let epoch = Epoch::clone(&self.epoch);
        std::thread::spawn(move || {
            let result = crate::act(&home, &action);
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
        let mut needed = 0;
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let mut dc = RasterCtx::new(&mut gfx, &self.font, self.scale);
            let frame = view::Frame {
                w: i32::try_from(size.width).unwrap_or(i32::MAX),
                h: i32::try_from(size.height).unwrap_or(i32::MAX),
                scale: self.scale,
                skip: self.scroll.skip,
            };
            if self.pane.is_open() {
                // 바탕과 머리띠만 그리고(줄 없이) 그 아래에 설정 화면을 올린다.
                view::paint(&mut dc, &self.theme, &[], &mut self.controls, frame);
                needed = self
                    .pane
                    .paint_body(&mut dc, &self.theme, frame.w, frame.h, frame.scale);
                self.scroll.hidden = 0;
            } else {
                self.scroll.hidden =
                    view::paint(&mut dc, &self.theme, &self.rows, &mut self.controls, frame);
            }
            self.pane
                .paint_toggle(&mut dc, &self.theme, frame.w, frame.scale);
        }
        buf.present()
            .map_err(|e| format!("cannot show the drawn frame: {e}"))?;
        // 설정 화면이 창보다 길면 창을 키운다(줄이지는 않는다). 같은 높이를 두 번 청하지 않는다 — 화면이 작아
        // OS가 들어주지 않아도 그릴 때마다 되풀이하지 않게.
        // 최대화 · 전체 화면인 창은 그대로 둔다(크기를 청하면 Windows에서 최대화가 풀린다). 설정 화면이 닫혀
        // 있으면 청한 기록을 지운다 — 사용자가 창을 줄인 뒤 다시 열면 또 맞춘다.
        if needed == 0 {
            self.pane_asked = 0;
        } else {
            self.pane_fit = Some((needed, i32::try_from(size.height).unwrap_or(i32::MAX)));
        }
        if self.pane.take_stale() {
            win.request_redraw();
        }
        let fixed = win.is_maximized() || win.fullscreen().is_some();
        if !fixed
            && needed > i32::try_from(size.height).unwrap_or(i32::MAX)
            && needed != self.pane_asked
        {
            self.pane_asked = needed;
            if let Ok(height) = u32::try_from(needed) {
                let _ = win.request_inner_size(winit::dpi::PhysicalSize::new(size.width, height));
                win.request_redraw();
            }
        }
        Ok(())
    }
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
    /// 설정 화면을 연 채로 띄운다(설정 화면이 다 보이는지 화면 그림으로 본다).
    pub(crate) settings: bool,
    /// 처음 창 높이(논리 px). 없으면 평소 높이.
    pub(crate) height: Option<u32>,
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
    let el = EventLoop::<Msg>::with_user_event()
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
    let mut app = App {
        window: None,
        surface: None,
        ctx: None,
        font,
        // 창이 뜨기 전에는 OS의 밝게/어둡게를 모른다 — 뜨면 맞춘다(`resumed`).
        theme: theme_for(prefs.theme, None),
        theme_mode: prefs.theme,
        scale: 1.0,
        home: home.clone(),
        proxy: el.create_proxy(),
        epoch: Epoch::clone(&epoch),
        shown: 0,
        rows: compose(&model, notice.as_ref()),
        model,
        notice,
        conf_noticed,
        controls: {
            let mut controls = view::Controls::with_confirm_ms(prefs.confirm_ms);
            controls.set_copy_timing(prefs.copy_ms, prefs.flash_hold_ms, prefs.flash_ms);
            controls
        },
        pane: Pane::new(&prefs, trial.settings),
        pane_asked: 0,
        pane_fit: None,
        start_height: trial.height,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 창을 만드는 자리는 하나이고 그 뒤에 작업 표시줄 우회를 단다 — 창을 만드는 자리가 늘면 우회를 빠뜨린 창이
    /// Windows에서 멈출 수 있다. `skip_taskbar`를 쓰면 우회가 그 일까지 건너뛰므로 함께 쓰지 않는다.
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
    fn a_pane_answer_writes_notes_only_when_something_was_switched() {
        let answer = |logins, relay| PaneAnswer {
            values: PaneValues::default(),
            logins,
            relay,
        };
        assert_eq!(pane_notes(&answer(Vec::new(), None)), None);
        assert_eq!(
            pane_notes(&answer(vec![Ok(None)], None)),
            Some((None, None))
        );
        assert_eq!(
            pane_notes(&answer(vec![Ok(Some("note".to_owned()))], None)),
            Some((None, Some("note".to_owned())))
        );
        let (problem, remark) = pane_notes(&answer(
            vec![Ok(Some("n".to_owned())), Err("why".to_owned())],
            None,
        ))
        .expect("notes");
        assert!(problem.expect("problem").contains("why"));
        assert_eq!(remark, Some("n".to_owned()));
        let (problem, _) =
            pane_notes(&answer(Vec::new(), Some(Err("no".to_owned())))).expect("notes");
        assert!(problem.expect("problem").contains("no"));
        assert_eq!(
            pane_notes(&answer(Vec::new(), Some(Ok("restart".to_owned())))),
            Some((None, Some("restart".to_owned())))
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
        use winit::window::Theme as Os;
        assert!(theme_for(ThemeMode::Dark, Some(Os::Light)).is_dark);
        assert!(!theme_for(ThemeMode::Light, Some(Os::Dark)).is_dark);
        assert!(!theme_for(ThemeMode::System, Some(Os::Light)).is_dark);
        assert!(theme_for(ThemeMode::System, Some(Os::Dark)).is_dark);
        // OS가 알려 주지 않으면(일부 Linux) 지금까지처럼 어둡게.
        assert!(theme_for(ThemeMode::System, None).is_dark);
    }

    #[test]
    fn closing_hides_only_when_a_tray_icon_can_bring_the_window_back() {
        // MC/DC: 두 조건이 각각 결과를 뒤집는다.
        assert!(close_hides(true, false));
        assert!(!close_hides(false, false), "no icon: closing quits");
        assert!(!close_hides(true, true), "a self-ending test window quits");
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
