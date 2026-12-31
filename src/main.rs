#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod audio;
mod data;
mod dictation;
mod guide;
mod history;
mod listening;
mod progress;
mod quiz;
mod raster;
mod report;
mod rules;
mod run;
mod shadow;
mod theme;
mod training;
mod traps;
mod writing;

use egui::ViewportId;
use raster::Raster;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, OwnedDisplayHandle};
use winit::window::{Window, WindowId};

struct Gfx {
    window: Rc<Window>,
    surface: softbuffer::Surface<OwnedDisplayHandle, Rc<Window>>,
    state: egui_winit::State,
    last_hash: u64,
    last_size: (u32, u32),
}

struct Host {
    ctx: egui::Context,
    gfx: Option<Gfx>,
    raster: Raster,
    app: app::App,
    next: Option<Instant>,
}

impl Host {
    fn schedule(&mut self, delay: Duration) {
        if let Some(t) = Instant::now().checked_add(delay) {
            self.next = Some(self.next.map_or(t, |n| n.min(t)));
        }
    }

    fn redraw(&mut self, el: &ActiveEventLoop) {
        let Some(g) = &mut self.gfx else { return };
        let input = g.state.take_egui_input(&g.window);
        let app = &mut self.app;
        let out = self.ctx.run_ui(input, |ui| app.ui(ui));
        g.state.handle_platform_output(&g.window, out.platform_output);
        let delay = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);

        self.raster.set_textures(&out.textures_delta);
        let tex_changed = !out.textures_delta.set.is_empty();
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let size = g.window.inner_size();
        let hash = hash_prims(&prims);
        // Si nada cambió en pantalla no se vuelve a pintar: ahorra CPU y batería.
        if hash != g.last_hash || tex_changed || (size.width, size.height) != g.last_size {
            if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
                if g.surface.resize(w, h).is_ok() {
                    if let Ok(mut buf) = g.surface.buffer_mut() {
                        buf.fill(0);
                        self.raster.paint(
                            &mut buf,
                            size.width as usize,
                            size.height as usize,
                            out.pixels_per_point,
                            &prims,
                        );
                        g.window.pre_present_notify();
                        if buf.present().is_ok() {
                            g.last_hash = hash;
                            g.last_size = (size.width, size.height);
                        }
                    }
                }
            }
        }
        self.raster.free_textures(&out.textures_delta);
        self.next = None;
        self.schedule(delay);
        if self.app.quit {
            el.exit();
        }
    }
}

fn hash_prims(prims: &[egui::ClippedPrimitive]) -> u64 {
    // FNV-1a por palabras de 32 bits.
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |x: u32| h = (h ^ x as u64).wrapping_mul(0x0100_0000_01b3);
    for p in prims {
        for f in [p.clip_rect.min.x, p.clip_rect.min.y, p.clip_rect.max.x, p.clip_rect.max.y] {
            add(f.to_bits());
        }
        if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
            for v in &m.vertices {
                for f in [v.pos.x, v.pos.y, v.uv.x, v.uv.y] {
                    add(f.to_bits());
                }
                add(u32::from_le_bytes(v.color.to_array()));
            }
        }
    }
    h
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("TOEFL ITP Practice")
            .with_inner_size(winit::dpi::LogicalSize::new(1200.0, 850.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(800.0, 560.0));
        let made = el.create_window(attrs).map_err(|e| e.to_string()).and_then(|w| {
            let window = Rc::new(w);
            let context = softbuffer::Context::new(el.owned_display_handle()).map_err(|e| e.to_string())?;
            let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
            Ok((window, surface))
        });
        match made {
            Ok((window, surface)) => {
                let state = egui_winit::State::new(
                    self.ctx.clone(),
                    ViewportId::ROOT,
                    &*window,
                    Some(window.scale_factor() as f32),
                    None,
                    Some(2048),
                );
                window.request_redraw();
                self.gfx = Some(Gfx { window, surface, state, last_hash: 0, last_size: (0, 0) });
            }
            Err(e) => {
                eprintln!("No se pudo crear la ventana: {e}");
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        let Some(g) = &mut self.gfx else { return };
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.redraw(el),
            ev => {
                let r = g.state.on_window_event(&g.window, &ev);
                if matches!(ev, WindowEvent::Resized(_)) {
                    g.last_size = (0, 0);
                }
                if r.repaint {
                    g.window.request_redraw();
                }
            }
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, _: StartCause) {
        if self.next.is_some_and(|t| t <= Instant::now()) {
            self.next = None;
            if let Some(g) = &self.gfx {
                g.window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(match self.next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.app.shutdown();
        self.gfx = None;
    }
}

fn main() {
    let el = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("No se pudo iniciar la ventana: {e}");
            std::process::exit(1);
        }
    };
    let ctx = egui::Context::default();
    let app = app::App::new(&ctx);
    let mut host = Host { ctx, gfx: None, raster: Raster::default(), app, next: None };
    if let Err(e) = el.run_app(&mut host) {
        eprintln!("Error: {e}");
    }
}
