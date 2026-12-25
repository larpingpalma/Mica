//! Opens the window and passes everything that happens to it on to the app.

use crate::app::explorer::MicaExplorerApp;
use crate::config::persistence::LoadedSettings;
use crate::ui::app_icon::render_app_icon_rgba;
use crate::windows::painter::{MAX_TEXTURE_SIDE, Painter};
use crate::windows::window::{self, dispatch_due_timers};
use egui::{Context, FullOutput, TexturesDelta, ViewportBuilder, ViewportId, ViewportInfo};
use egui_system_font_provider::SystemFontProvider;
use egui_winit::accesskit_winit::{self, WindowEvent as AccessEvent};
use egui_winit::winit;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, DeviceEvents, EventLoop, EventLoopProxy};
use winit::platform::windows::{WindowAttributesExtWindows, WindowExtWindows};
use winit::window::{Icon, Window, WindowId};

type Failure = Box<dyn Error>;

const MIN_SIZE: [f32; 2] = [500.0, 320.0];
/// How long to wait for a graphics driver that is gone, for example because it is updated.
const DRIVER_RETRY: Duration = Duration::from_millis(500);

/// Open the window and return once it was closed.
pub fn run(loaded: LoadedSettings, start: Option<PathBuf>) -> Result<(), Failure> {
    let event_loop = EventLoop::with_user_event().build()?;
    event_loop.listen_device_events(DeviceEvents::Never);
    let mut host = Host {
        launch: Some((loaded, start)),
        proxy: event_loop.create_proxy(),
        main: None,
        failure: None,
    };
    event_loop.run_app(&mut host)?;
    host.failure.map_or(Ok(()), Err)
}

#[derive(Debug)]
enum Wake {
    Repaint { at: Instant, pass: u64 },
    Accessibility(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for Wake {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Accessibility(event)
    }
}

struct Host {
    launch: Option<(LoadedSettings, Option<PathBuf>)>,
    proxy: EventLoopProxy<Wake>,
    main: Option<MainWindow>,
    failure: Option<Failure>,
}

impl Host {
    /// Let the window handle something, then close it or wait for its next frame.
    fn with_main(
        &mut self,
        event_loop: &ActiveEventLoop,
        handle: impl FnOnce(&mut MainWindow) -> After,
    ) {
        let Some(main) = &mut self.main else {
            return;
        };
        if handle(main) == After::Close {
            main.app.on_exit();
            self.main = None;
            event_loop.exit();
            return;
        }
        event_loop.set_control_flow(match main.next_frame {
            Some(at) if at <= Instant::now() => {
                main.next_frame = None;
                main.window.request_redraw();
                ControlFlow::Wait
            }
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}

impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some((loaded, start)) = self.launch.take() else {
            return;
        };
        match MainWindow::open(event_loop, &self.proxy, loaded, start) {
            Ok(main) => self.main = Some(main),
            Err(error) => {
                self.failure = Some(error);
                event_loop.exit();
            }
        }
        self.with_main(event_loop, |main| {
            // A hidden window is never asked to paint. Showing it only now avoids a flash.
            let after = main.frame(event_loop);
            main.window.set_visible(true);
            after
        });
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, _cause: winit::event::StartCause) {
        self.with_main(event_loop, |_| After::Continue);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, wake: Wake) {
        self.with_main(event_loop, |main| match wake {
            Wake::Repaint { at, pass } => {
                // Skip requests from before the latest frame.
                let done = main.ctx.cumulative_pass_nr();
                if done == pass || done == pass + 1 {
                    main.schedule(at);
                }
                After::Continue
            }
            Wake::Accessibility(event) => main.on_accessibility(event_loop, &event.window_event),
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        self.with_main(event_loop, |main| main.on_event(event_loop, &event));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    Continue,
    Close,
}

struct MainWindow {
    app: MicaExplorerApp,
    painter: Option<Painter>,
    input: egui_winit::State,
    max_texture_side: usize,
    info: ViewportInfo,
    next_frame: Option<Instant>,
    ctx: Context,
    hwnd: isize,
    window: Window,
}

impl MainWindow {
    fn open(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<Wake>,
        loaded: LoadedSettings,
        start: Option<PathBuf>,
    ) -> Result<Self, Failure> {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(2).unwrap_or(o.max_passes));
        ctx.add_font_provider(Arc::new(SystemFontProvider::new()));

        let settings = &loaded.settings;
        let builder = ViewportBuilder::default()
            .with_title("Mica")
            .with_decorations(false)
            .with_transparent(true)
            // Mica handles dropped files itself, to support folders as targets.
            .with_drag_and_drop(false)
            .with_visible(false)
            .with_inner_size([
                settings.window_width.max(MIN_SIZE[0]),
                settings.window_height.max(MIN_SIZE[1]),
            ])
            .with_min_inner_size(MIN_SIZE);
        // The painter brings its own surface. The default one would be an opaque sheet of white
        // between the glass and what we draw.
        let attributes = egui_winit::create_winit_window_attributes(&ctx, builder.clone())
            .with_no_redirection_bitmap(true);
        let window = event_loop.create_window(attributes)?;
        egui_winit::apply_viewport_builder_to_window(&ctx, &window, &builder);
        let scale = window.scale_factor();
        window.set_window_icon(icon(16.0 * scale));
        window.set_taskbar_icon(icon(32.0 * scale));

        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            return Err("The window has no handle.".into());
        };
        let hwnd = handle.hwnd.get();

        let mut input = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(scale as f32),
            window.theme(),
            Some(MAX_TEXTURE_SIDE),
        );
        input.set_clipboard_shortcuts(false);
        input.init_accesskit(event_loop, &window, proxy.clone());
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &ctx, &window, true);

        let repaint = proxy.clone();
        ctx.set_request_repaint_callback(move |request| {
            // Waiting "forever" is too long to add to the clock.
            if let Some(at) = Instant::now().checked_add(request.delay) {
                let pass = request.current_cumulative_pass_nr;
                let _ = repaint.send_event(Wake::Repaint { at, pass });
            }
        });

        Ok(Self {
            painter: Some(Painter::new(hwnd)?),
            app: MicaExplorerApp::new(&ctx, hwnd, loaded, start),
            input,
            max_texture_side: MAX_TEXTURE_SIDE,
            info,
            next_frame: None,
            ctx,
            hwnd,
            window,
        })
    }

    fn schedule(&mut self, at: Instant) {
        self.next_frame = Some(self.next_frame.map_or(at, |next| next.min(at)));
    }

    fn on_event(&mut self, event_loop: &ActiveEventLoop, event: &WindowEvent) -> After {
        match event {
            WindowEvent::RedrawRequested => return self.frame(event_loop),
            WindowEvent::CloseRequested => return After::Close,
            _ => {}
        }
        let response = self.input.on_window_event(&self.window, event);
        if let WindowEvent::CursorEntered { device_id } = *event
            && let Some((x, y)) = window::mouse_position(self.hwnd)
        {
            // After a menu closes, the mouse can be back without having moved. A click would be
            // lost then, because egui does not know where it is.
            let moved = WindowEvent::CursorMoved {
                device_id,
                position: (f64::from(x), f64::from(y)).into(),
            };
            let _ = self.input.on_window_event(&self.window, &moved);
        }
        if matches!(event, WindowEvent::Resized(_)) {
            // Paint right away, or the edges trail behind the mouse.
            return self.frame(event_loop);
        }
        if response.repaint {
            self.schedule(Instant::now());
        }
        After::Continue
    }

    fn on_accessibility(&mut self, event_loop: &ActiveEventLoop, event: &AccessEvent) -> After {
        match event {
            AccessEvent::InitialTreeRequested => {
                self.ctx.enable_accesskit();
                return self.frame(event_loop);
            }
            AccessEvent::ActionRequested(request) => {
                self.input.on_accesskit_action_request(request.clone());
                self.schedule(Instant::now());
            }
            AccessEvent::AccessibilityDeactivated => self.ctx.disable_accesskit(),
        }
        After::Continue
    }

    fn frame(&mut self, event_loop: &ActiveEventLoop) -> After {
        self.next_frame = None;
        let size: [u32; 2] = self.window.inner_size().into();
        if size.contains(&0) {
            // Minimized. Windows reports a new size once the window is back.
            return After::Continue;
        }
        dispatch_due_timers();

        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &self.window, false);
        let mut input = self.input.take_egui_input(&self.window);
        input.viewports = std::iter::once((ViewportId::ROOT, self.info.clone())).collect();
        self.app.prepare_input(&self.ctx, &mut input);
        let FullOutput {
            platform_output,
            mut textures_delta,
            shapes,
            pixels_per_point,
            viewport_output,
        } = self.ctx.run_ui(input, |ui| self.app.ui(ui));

        self.input.handle_platform_output_with_event_loop(
            &self.window,
            event_loop,
            platform_output,
        );
        let primitives = self.ctx.tessellate(shapes, pixels_per_point);
        let painted = self.painter.as_mut().is_some_and(|painter| {
            painter
                .paint(size, pixels_per_point, &primitives, &mut textures_delta)
                .is_ok()
        });
        if !painted {
            self.renew_painter(&mut textures_delta);
        }

        for output in viewport_output.into_values() {
            egui_winit::process_viewport_commands(
                &self.ctx,
                &mut self.info,
                output.commands,
                &self.window,
                &mut Vec::new(),
            );
        }
        if self.info.close_requested() {
            After::Close
        } else {
            After::Continue
        }
    }

    /// The graphics driver was updated or crashed, and all textures are gone with it.
    fn renew_painter(&mut self, lost: &mut TexturesDelta) {
        lost.clear();
        // The window can only have one painter at a time.
        self.painter = None;
        self.painter = Painter::new(self.hwnd).ok();
        self.app.forget_images();
        // With a different limit, egui draws all letters again.
        self.max_texture_side = MAX_TEXTURE_SIDE * 2 - 1 - self.max_texture_side;
        self.input.set_max_texture_side(self.max_texture_side);
        self.schedule(Instant::now() + DRIVER_RETRY);
    }
}

fn icon(size: f64) -> Option<Icon> {
    let size = size.round() as u32;
    Icon::from_rgba(render_app_icon_rgba(size), size, size).ok()
}
