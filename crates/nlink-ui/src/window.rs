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

use crate::model::Model;
use crate::view;

/// 상태를 다시 묻는 간격. 창이 떠 있는 동안에만 돈다.
const REFRESH: Duration = Duration::from_secs(2);

struct App {
    window: Option<Rc<Window>>,
    // 버퍼보다 먼저 버려지면 안 된다 — 필드 순서대로 버려지므로 surface를 앞에 둔다.
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    ctx: Option<softbuffer::Context<Rc<Window>>>,
    font: Font,
    theme: Theme,
    scale: f32,
    model: Model,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("model", &self.model)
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
        let Ok(win) = el.create_window(attrs) else {
            eprintln!("nexa-link-ui: cannot open a window");
            el.exit();
            return;
        };
        let win = Rc::new(win);
        #[allow(clippy::cast_possible_truncation)]
        {
            self.scale = win.scale_factor() as f32;
        }
        match softbuffer::Context::new(win.clone()) {
            Ok(ctx) => {
                match softbuffer::Surface::new(&ctx, win.clone()) {
                    Ok(s) => self.surface = Some(s),
                    Err(e) => eprintln!("nexa-link-ui: cannot draw into the window: {e}"),
                }
                self.ctx = Some(ctx);
            }
            Err(e) => eprintln!("nexa-link-ui: cannot draw into the window: {e}"),
        }
        self.window = Some(win);
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, model: Model) {
        // 바뀐 것이 없으면 다시 그리지 않는다(유휴에는 아무 일도 하지 않게).
        if self.model != model {
            self.model = model;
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
            WindowEvent::RedrawRequested => self.paint(),
            _ => {}
        }
    }
}

impl App {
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
                &self.model,
                i32::try_from(size.width).unwrap_or(i32::MAX),
                i32::try_from(size.height).unwrap_or(i32::MAX),
                self.scale,
            );
        }
        let _ = buf.present();
    }
}

/// 상태를 주기적으로 물어 창에 넘긴다. 창이 닫혀 받는 쪽이 사라지면 끝난다.
fn refresher(home: PathBuf, proxy: EventLoopProxy<Model>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(REFRESH);
        let model = crate::load(&home);
        if proxy.send_event(model).is_err() {
            break;
        }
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
        model: crate::load(&home),
    };
    refresher(home, el.create_proxy());
    el.run_app(&mut app)
        .map_err(|e| format!("the window system stopped: {e}"))
}
