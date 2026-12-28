//! Uma janela nossa com conteúdo do egui: as configurações e o editor.
//!
//! Só existe enquanto está aberta: fechar libera tudo (janela, fontes,
//! texturas). É desenhada na mesma GPU dos buddies, e só quando algo muda.
//!
//! A barra de título é nossa, e arrastar também: pelo Windows, o loop de
//! eventos pararia enquanto a janela é movida, e os buddies com ele.

use std::sync::Arc;
use std::time::Instant;

use egui::{FontData, FontDefinitions, FontFamily, FontTweak, Ui, ViewportId};
use egui_wgpu::{RendererOptions, ScreenDescriptor};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::{CornerPreference, IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Icon, Window, WindowId};

use crate::cursors;
use crate::gpu::Gpu;
use crate::input;
use crate::overlay;
use crate::theme::theme;
use crate::widgets::SEMIBOLD;

pub struct Pane {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    pub ctx: egui::Context,
    input: egui_winit::State,
    /// Arrastando: do canto da janela até o mouse.
    grab: Option<[f32; 2]>,
    /// Quando desenhar de novo sem nenhum evento (animações).
    repaint_at: Option<Instant>,
}

/// As do tema, que são do Windows: as do egui só aumentariam o executável.
pub fn fonts() -> Result<FontDefinitions, String> {
    let folder = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut fonts = FontDefinitions::empty();
    let font = &theme().font;
    for (family, file) in [(FontFamily::Proportional, font.regular), (FontFamily::Name(SEMIBOLD.into()), font.bold)] {
        let path = format!(r"{folder}\Fonts\{file}");
        let data = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let tweak = FontTweak { y_offset_factor: font.shift, ..Default::default() };
        fonts.font_data.insert(file.into(), Arc::new(FontData::from_owned(data).tweak(tweak)));
        fonts.families.insert(family, vec![file.into()]);
    }
    let normal = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(FontFamily::Monospace, normal);
    Ok(fonts)
}

impl Pane {
    /// Cria a janela, ainda escondida (ver [`Pane::show`]). Canto e tamanho em
    /// pixels.
    pub fn open(
        event_loop: &ActiveEventLoop,
        instance: &wgpu::Instance,
        gpu: &Gpu,
        (title, icon): (&str, u16),
        corner: [i32; 2],
        size: [f32; 2],
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts()?);
        ctx.set_theme(egui::Theme::Light);

        let attrs = Window::default_attributes()
            .with_title(title)
            .with_window_icon(Icon::from_resource(icon, None).ok())
            .with_position(PhysicalPosition::new(corner[0], corner[1]))
            .with_inner_size(PhysicalSize::new(size[0] as u32, size[1] as u32))
            .with_decorations(false)
            .with_resizable(false)
            .with_corner_preference(match theme().skin {
                Some(_) => CornerPreference::DoNotRound,
                None => CornerPreference::Round,
            })
            // Igual às dos buddies: a apresentação é pelo DirectComposition.
            .with_no_redirection_bitmap(true)
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attrs)?);

        let surface = instance.create_surface(window.clone())?;
        let inner = window.inner_size();
        let mut surface_config = surface
            .get_default_config(&gpu.adapter, inner.width.max(1), inner.height.max(1))
            .ok_or(t!("a GPU não aceita a janela", "the GPU does not accept the window"))?;
        surface_config.format = gpu.format;
        surface_config.alpha_mode = gpu.alpha_mode;
        surface_config.present_mode = gpu.present_mode;
        surface.configure(&gpu.device, &surface_config);
        let options = RendererOptions { dithering: false, ..Default::default() };
        let renderer = egui_wgpu::Renderer::new(&gpu.device, gpu.format, options);

        let limit = gpu.device.limits().max_texture_dimension_2d as usize;
        let scale = Some(window.scale_factor() as f32);
        let input = egui_winit::State::new(ctx.clone(), ViewportId::ROOT, &window, scale, None, Some(limit));
        Ok(Self { window, surface, surface_config, renderer, ctx, input, grab: None, repaint_at: None })
    }

    /// Aparece, já desenhada, e vem para a frente.
    pub fn show(&self) {
        self.window.set_visible(true);
        self.focus();
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Como ela aparece em [`crate::windows::WindowInfo::id`].
    pub fn handle(&self) -> Option<usize> {
        overlay::hwnd(&self.window).map(|h| h as usize)
    }

    pub fn corner(&self) -> [i32; 2] {
        let corner = self.window.outer_position().unwrap_or_default();
        [corner.x, corner.y]
    }

    /// Traz para a frente.
    pub fn focus(&self) {
        self.window.set_minimized(false);
        self.window.focus_window();
    }

    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// Pede o desenho que estiver na hora. Devolve quando é o próximo.
    pub fn next_repaint(&mut self, now: Instant) -> Option<Instant> {
        if self.repaint_at.is_some_and(|t| t <= now) {
            self.repaint_at = None;
            self.window.request_redraw();
        }
        self.repaint_at
    }

    /// Trata um evento da janela. `true` = é hora de desenhar.
    pub fn on_event(&mut self, gpu: &Gpu, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::RedrawRequested => return true,
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                (self.surface_config.width, self.surface_config.height) = (size.width, size.height);
                self.surface.configure(&gpu.device, &self.surface_config);
            }
            WindowEvent::Focused(false) => self.grab = None,
            _ => {}
        }
        if self.input.on_window_event(&self.window, event).repaint {
            self.window.request_redraw();
        }
        false
    }

    /// Leva a janela com o mouse enquanto `dragging`.
    pub fn drag(&mut self, dragging: bool) {
        if !dragging {
            self.grab = None;
            return;
        }
        let Some(cursor) = input::cursor_position() else { return };
        match self.grab {
            None => {
                let corner = self.window.outer_position().unwrap_or_default();
                self.grab = Some([cursor[0] - corner.x as f32, cursor[1] - corner.y as f32]);
            }
            Some([x, y]) => {
                let corner = PhysicalPosition::new((cursor[0] - x) as i32, (cursor[1] - y) as i32);
                self.window.set_outer_position(corner);
            }
        }
    }

    /// Monta com `add` (que pode ser chamado mais de uma vez: vale a última) e
    /// desenha.
    pub fn paint(&mut self, gpu: &Gpu, add: impl FnMut(&mut Ui)) {
        let raw = self.input.take_egui_input(&self.window);
        let output = self.ctx.run_ui(raw, add);
        let mut platform = output.platform_output;
        if let Some(hwnd) = overlay::hwnd(&self.window) {
            let (inside, down) = self.ctx.input(|i| (i.pointer.has_pointer(), i.pointer.primary_down()));
            platform.cursor_icon = cursors::replace(hwnd, platform.cursor_icon, inside, down);
        }
        self.input.handle_platform_output(&self.window, platform);
        let delay = output.viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay);
        self.repaint_at = delay.and_then(|d| Instant::now().checked_add(d));

        let shapes = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let mut textures = output.textures_delta;
        self.draw(gpu, &shapes, &textures, output.pixels_per_point);
        // O egui confere que elas foram tratadas.
        textures.clear();
    }

    fn draw(
        &mut self,
        gpu: &Gpu,
        shapes: &[egui::ClippedPrimitive],
        textures: &egui::TexturesDelta,
        pixels_per_point: f32,
    ) {
        // As texturas vêm uma vez só: guardar mesmo que o quadro seja pulado.
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.renderer.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                drop(frame);
                None
            }
            // Minimizada ou coberta: um evento avisa quando voltar.
            wgpu::CurrentSurfaceTexture::Occluded => return self.free(textures),
            _ => None,
        };
        let Some(frame) = frame else {
            self.surface.configure(&gpu.device, &self.surface_config);
            self.window.request_redraw();
            return self.free(textures);
        };

        let screen = ScreenDescriptor {
            size_in_pixels: [self.surface_config.width, self.surface_config.height],
            pixels_per_point,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("janela") });
        let mut commands = self.renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, shapes, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("janela"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(match theme().skin {
                            Some(_) => wgpu::Color::TRANSPARENT,
                            None => wgpu::Color::WHITE,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.renderer.render(&mut pass.forget_lifetime(), shapes, &screen);
        }
        commands.push(encoder.finish());
        gpu.queue.submit(commands);
        self.window.pre_present_notify();
        gpu.queue.present(frame);
        self.free(textures);
    }

    fn free(&mut self, textures: &egui::TexturesDelta) {
        for id in &textures.free {
            self.renderer.free_texture(id);
        }
    }
}
