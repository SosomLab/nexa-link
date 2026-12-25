//! 창 껍질 — winit 창 + softbuffer 버퍼에 `view::paint`를 올린다. 상태는 따로 도는 스레드가 제어 통로에
//! 물어 가져와 이벤트로 넘긴다(제어 통로 호출은 기다림이 있어 화면 스레드에서 부르지 않는다).

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::Theme;
use nexa_gfx::{Font, Surface};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::model::{Agent, Model, Tone};
use crate::view;

/// 상태를 다시 묻는 간격. 창이 떠 있는 동안에만 돈다.
const REFRESH: Duration = Duration::from_secs(2);

struct App {
    window: Option<Rc<Window>>,
    // 필드는 적힌 순서대로 버려진다 — 그리는 면(surface)을 그것이 기대는 ctx보다 먼저 버리려고 앞에 둔다.
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    ctx: Option<softbuffer::Context<Rc<Window>>>,
    font: Font,
    theme: Theme,
    scale: f32,
    /// 지금 화면에 올라 있는 줄. 새 상태가 와도 이 줄들이 같으면 다시 그리지 않는다.
    lines: Vec<(Tone, String)>,
    /// 창을 띄우거나 그릴 면을 얻지 못한 까닭 — 있으면 `run`이 실패로 끝난다(빈 창 · 종료 코드 0으로 남지 않게).
    error: Option<String>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("lines", &self.lines)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl ApplicationHandler<Model> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(view::TITLE)
            .with_inner_size(winit::dpi::LogicalSize::new(520.0, 560.0));
        let win = match el.create_window(attrs) {
            Ok(win) => win,
            Err(e) => return self.fail(el, format!("cannot open a window: {e}")),
        };
        let win = Rc::new(win);
        #[allow(clippy::cast_possible_truncation)]
        {
            self.scale = win.scale_factor() as f32;
        }
        let ctx = match softbuffer::Context::new(win.clone()) {
            Ok(ctx) => ctx,
            Err(e) => return self.fail(el, format!("cannot draw into the window: {e}")),
        };
        match softbuffer::Surface::new(&ctx, win.clone()) {
            Ok(s) => self.surface = Some(s),
            Err(e) => return self.fail(el, format!("cannot draw into the window: {e}")),
        }
        self.ctx = Some(ctx);
        self.window = Some(win);
        self.request_redraw();
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, model: Model) {
        // 화면에 오를 줄이 같으면 다시 그리지 않는다(유휴에는 아무 일도 하지 않게). 모델째 견주면 켜진 시간이
        // 초 단위로 달라 늘 다르다 — 줄에는 분 단위로만 오른다.
        let lines = model.lines();
        if self.lines != lines {
            self.lines = lines;
            self.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.scale = scale_factor as f32;
                }
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                el.exit();
            }
            // 크기가 바뀌면 버퍼가 새로 잡힌다 — OS가 다시 그리라고 하지 않는 곳에서도 그린다.
            WindowEvent::Resized(_) => self.request_redraw(),
            WindowEvent::RedrawRequested => self.paint(),
            _ => {}
        }
    }
}

impl App {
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

    fn paint(&mut self) {
        let (Some(win), Some(surface)) = (self.window.clone(), self.surface.as_mut()) else {
            return;
        };
        let size = win.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else {
            return;
        };
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let mut dc = RasterCtx::new(&mut gfx, &self.font, self.scale);
            view::paint(
                &mut dc,
                &self.theme,
                &self.lines,
                i32::try_from(size.width).unwrap_or(i32::MAX),
                i32::try_from(size.height).unwrap_or(i32::MAX),
                self.scale,
            );
        }
        let _ = buf.present();
    }
}

/// 상태를 주기적으로 물어 창에 넘긴다(첫 물음은 바로). 창이 닫혀 받는 쪽이 사라지면 끝난다.
fn refresher(home: PathBuf, proxy: EventLoopProxy<Model>) {
    std::thread::spawn(move || loop {
        let model = crate::load(&home);
        if proxy.send_event(model).is_err() {
            break;
        }
        std::thread::sleep(REFRESH);
    });
}

/// 창을 띄우고 닫힐 때까지 돈다.
pub(crate) fn run(home: PathBuf) -> Result<(), String> {
    let found = nexa_font::system_ui_font().ok_or("cannot find a system font to draw text with")?;
    let font = Font::from_static(found.data, found.index)
        .map_err(|e| format!("cannot load the system font {}: {e:?}", found.name))?;
    let el = EventLoop::<Model>::with_user_event()
        .build()
        .map_err(|e| format!("cannot start the window system: {e}"))?;
    // 기다리는 동안에는 깨어나지 않는다(이벤트가 올 때만).
    el.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        window: None,
        surface: None,
        ctx: None,
        font,
        theme: Theme::dark(),
        scale: 1.0,
        // 첫 물음도 화면 스레드에서 하지 않는다(답이 늦으면 창이 그만큼 늦게 뜬다).
        lines: Model {
            home: home.clone(),
            agent: Agent::Loading,
        }
        .lines(),
        error: None,
    };
    refresher(home, el.create_proxy());
    el.run_app(&mut app)
        .map_err(|e| format!("the window system stopped: {e}"))?;
    app.error.map_or(Ok(()), Err)
}
