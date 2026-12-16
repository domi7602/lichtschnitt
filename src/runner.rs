//! Ereignisschleife: egui + Software-Renderer auf einem randlosen
//! Vollbildfenster (winit + softbuffer), im selben Stil wie das
//! System-Dashboard – ohne GPU-Abhängigkeit.

use std::error::Error;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{Context, ViewportBuilder, ViewportId};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

use crate::app::App;

/// Inhalt eines Fensters: Overlay-Editor oder Startfenster.
pub trait Screen {
    fn viewport(&self) -> ViewportBuilder;
    /// `Some` = Fenster nach Erzeugung auf diese Größe/Position (0,0) zwingen.
    fn forced_size(&self) -> Option<(u32, u32)>;
    fn ui(&mut self, ui: &mut egui::Ui);
    fn should_exit(&self) -> bool;
}

impl Screen for App {
    fn viewport(&self) -> ViewportBuilder {
        App::viewport(self)
    }
    fn forced_size(&self) -> Option<(u32, u32)> {
        Some(self.screen_size())
    }
    fn ui(&mut self, ui: &mut egui::Ui) {
        App::ui(self, ui)
    }
    fn should_exit(&self) -> bool {
        self.should_exit
    }
}

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn run(app: Box<dyn Screen>) -> Result<()> {
    let events = EventLoop::<Instant>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let ctx = Context::default();
    ctx.set_visuals(egui::Visuals::dark());
    ctx.set_request_repaint_callback(move |request| {
        if let Some(at) = Instant::now().checked_add(request.delay) {
            let _ = proxy.send_event(at);
        }
    });
    let viewport = app.viewport();
    let mut runner = Runner {
        ctx,
        viewport,
        app: Some(app),
        desktop: None,
        error: None,
        next: None,
        ready: Instant::now(),
    };
    events.run_app(&mut runner)?;
    runner.error.map_or(Ok(()), Err)
}

#[derive(Default)]
struct Frame {
    size: [u32; 2],
    scale: f32,
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Frame {
    fn reusable(&self, next: &Self, age: u8, textures: &egui::TexturesDelta) -> bool {
        age == 1
            && textures.is_empty()
            && self.size == next.size
            && self.scale == next.scale
            && self.shapes == next.shapes
    }
}

struct Desktop {
    app: Box<dyn Screen>,
    renderer: EguiSoftwareRender,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    input: egui_winit::State,
    window: Rc<Window>,
    hidden: bool,
    previous: Frame,
}

impl Desktop {
    fn new(
        ctx: &Context,
        events: &ActiveEventLoop,
        viewport: &ViewportBuilder,
        app: Box<dyn Screen>,
    ) -> Result<Self> {
                let window = Rc::new(egui_winit::create_window(ctx, events, viewport)?);
        // Unter Cinnamon/Muffin kam das Fenster trotz ViewportBuilder-Maßen in
        // 800×600 hoch (und `with_fullscreen` wurde ignoriert). Deshalb Größe
        // und Position nach der Erzeugung physikalisch explizit setzen.
        if let Some((sw, sh)) = app.forced_size() {
            window.set_outer_position(winit::dpi::PhysicalPosition::new(0, 0));
            let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(sw, sh));
        }
        window.focus_window();
        let display = softbuffer::Context::new(window.clone())?;
        let surface = softbuffer::Surface::new(&display, window.clone())?;
        let input = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );
        window.request_redraw();
        Ok(Self {
            app,
            renderer: EguiSoftwareRender::new(ColorFieldOrder::Bgra),
            surface,
            input,
            window,
            hidden: false,
            previous: Frame::default(),
        })
    }

    /// Zeichnet einen Frame; `Ok(true)` bedeutet: Fenster soll geschlossen werden.
    fn paint(&mut self, ctx: &Context) -> Result<bool> {
        let window = &self.window;
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(self.app.should_exit());
        };
        let mut input = self.input.take_egui_input(window);
        let info = input.viewports.entry(ViewportId::ROOT).or_default();
        egui_winit::update_viewport_info(info, ctx, window, false);
        let mut out = ctx.run_ui(input, |ui| self.app.ui(ui));
        self.input
            .handle_platform_output(window, out.platform_output);
        self.surface.resize(w, h)?;
        let mut buffer = self.surface.buffer_mut()?;
        let frame = Frame {
            size: [w.get(), h.get()],
            scale: out.pixels_per_point,
            shapes: out.shapes,
        };
        if !self
            .previous
            .reusable(&frame, buffer.age(), &out.textures_delta)
        {
            let meshes = ctx.tessellate(frame.shapes.clone(), frame.scale);
            let mut target = BufferMutRef::new(
                bytemuck::cast_slice_mut(&mut buffer),
                w.get() as usize,
                h.get() as usize,
            );
            self.renderer.render(
                &mut target,
                &meshes,
                &out.textures_delta,
                out.pixels_per_point,
            );
            self.previous = frame;
        }
        window.pre_present_notify();
        buffer.present()?;
        if let Some(viewport) = out.viewport_output.remove(&ViewportId::ROOT) {
            let info = self
                .input
                .egui_input_mut()
                .viewports
                .entry(ViewportId::ROOT)
                .or_default();
            egui_winit::process_viewport_commands(
                ctx,
                info,
                viewport.commands,
                window,
                &mut Vec::new(),
            );
        }
        Ok(self.app.should_exit())
    }
}

struct Runner {
    ctx: Context,
    viewport: ViewportBuilder,
    app: Option<Box<dyn Screen>>,
    desktop: Option<Desktop>,
    error: Option<Box<dyn Error>>,
    next: Option<Instant>,
    ready: Instant,
}

impl ApplicationHandler<Instant> for Runner {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.desktop.is_none() {
            if let Some(app) = self.app.take() {
                match Desktop::new(&self.ctx, events, &self.viewport, app) {
                    Ok(desktop) => self.desktop = Some(desktop),
                    Err(err) => {
                        self.error = Some(err);
                        events.exit();
                    }
                }
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, at: Instant) {
        self.next = Some(self.next.map_or(at, |old| old.min(at)));
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(d) = &mut self.desktop else {
            return;
        };
        let response = d.input.on_window_event(&d.window, &event);
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Occluded(hidden) => {
                d.hidden = hidden;
                if !hidden {
                    self.next = Some(Instant::now());
                }
            }
            WindowEvent::RedrawRequested if !d.hidden => {
                self.next = None;
                self.ready = Instant::now() + Duration::from_secs_f64(1. / 60.);
                match d.paint(&self.ctx) {
                    Ok(true) => events.exit(),
                    Ok(false) => {}
                    Err(err) => {
                        self.error = Some(err);
                        events.exit();
                    }
                }
            }
            _ if response.repaint => self.next = Some(Instant::now()),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let mut flow = ControlFlow::Wait;
        if let (Some(d), Some(next)) = (&self.desktop, self.next) {
            let at = next.max(self.ready);
            if !d.hidden && at > Instant::now() {
                flow = ControlFlow::WaitUntil(at);
            } else {
                self.next = None;
                if !d.hidden {
                    d.window.request_redraw();
                }
            }
        }
        events.set_control_flow(flow);
    }
}
