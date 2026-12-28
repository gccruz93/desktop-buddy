//! Uma janela transparente por monitor, que não recebe cliques.
//! (Mesma técnica do desktop-rain: DirectComposition + alfa por pixel.)

use std::ptr;
use std::sync::Arc;
use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SetPropW, SetWindowPos, ShowWindow,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowLevel};

use crate::cursors;
use crate::gpu::Gpu;
use crate::monitors::Monitor;
use crate::scene::{Instance, Scene, Sheet};
use crate::system;

/// Janela já criada, antes de ter superfície de GPU.
pub struct MonitorWindow {
    pub window: Arc<Window>,
    pub monitor: Monitor,
}

pub fn open_window(
    event_loop: &ActiveEventLoop,
    monitor: Monitor,
) -> Result<MonitorWindow, Box<dyn std::error::Error>> {
    let r = monitor.rect;
    let attrs = Window::default_attributes()
        .with_title(system::app_name())
        .with_position(PhysicalPosition::new(r.left as i32, r.top as i32))
        .with_inner_size(PhysicalSize::new(r.width() as u32, r.height() as u32))
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        // Sem a superfície GDI da janela (aparecia como um retângulo branco
        // por baixo): só o conteúdo do DirectComposition é mostrado.
        .with_no_redirection_bitmap(true)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_active(false)
        .with_skip_taskbar(true)
        // Só aparece depois de marcada (ver `not_fullscreen`).
        .with_visible(false);

    let window = Arc::new(event_loop.create_window(attrs)?);
    // Cliques e o mouse atravessam a janela (WS_EX_TRANSPARENT).
    window.set_cursor_hittest(false)?;
    if let Some(hwnd) = hwnd(&window) {
        not_fullscreen(hwnd);
        // Ela só recebe o mouse em cima de algo que se pega.
        cursors::set(hwnd, Some(cursors::Kind::Grab), false);
    }
    // Sem roubar o foco, por causa do `with_active(false)`.
    window.set_visible(true);

    Ok(MonitorWindow { window, monitor })
}

/// Avisa o Windows que esta janela, apesar do tamanho, não é um app em tela
/// cheia. Sem isso ele ligaria o Não Perturbe enquanto o app estivesse aberto,
/// calando as notificações dos outros programas. Precisa vir antes de ela
/// aparecer.
fn not_fullscreen(hwnd: HWND) {
    let name = system::wide("NonRudeHWND");
    // SAFETY: `hwnd` é uma janela nossa, viva, e o nome termina em zero. O
    // valor é só uma marca (diferente de zero), não um ponteiro usado.
    unsafe { SetPropW(hwnd, name.as_ptr(), 1 as _) };
}

pub fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

/// Dados de um comando de desenho. O layout é o do `Draw` no `shader.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Draw {
    /// Canto superior esquerdo do monitor na área virtual, e seu tamanho.
    origin: [f32; 2],
    viewport: [f32; 2],
    sprite: Instance,
}

/// O que um monitor mostra: (sheet, sprite), na ordem de desenho.
type Frame = Vec<(Sheet, Instance)>;

/// Onde a GPU desenha.
struct Canvas {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

pub struct Overlay {
    pub window: Arc<Window>,
    /// `None` = sem GPU (ainda, ou porque ela reiniciou).
    canvas: Option<Canvas>,

    /// O quadro que está na janela, e o próximo sendo montado.
    shown: Frame,
    next: Frame,
    /// O que está na janela não vale mais: desenhar mesmo que nada mude.
    stale: bool,

    /// O monitor desta janela, como lido na última verificação.
    pub monitor: Monitor,
    /// Quando este monitor deve receber o próximo quadro.
    pub next_frame: Instant,
    /// Quadros apresentados desde a última leitura (`--fps-log`).
    pub frames: u32,
    /// Escondida porque há um app em tela cheia neste monitor.
    pub hidden: bool,
    /// A janela está recebendo o mouse (em vez de deixá-lo atravessar).
    hittest: bool,
    /// O cursor é o de quem está segurando algo.
    holding: bool,
}

impl Overlay {
    /// Falta a GPU: ver [`Overlay::attach`].
    pub fn new(window: MonitorWindow) -> Self {
        Self {
            window: window.window,
            canvas: None,
            shown: Frame::default(),
            next: Frame::default(),
            stale: true,
            monitor: window.monitor,
            next_frame: Instant::now(),
            frames: 0,
            hidden: false,
            hittest: false,
            holding: false,
        }
    }

    /// Passa a desenhar com `gpu` em `surface`. `false` se ela não aceita a janela.
    pub fn attach(&mut self, gpu: &Gpu, surface: wgpu::Surface<'static>) -> bool {
        let size = self.window.inner_size();
        let Some(mut config) = surface.get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1)) else {
            return false;
        };
        config.format = gpu.format;
        config.alpha_mode = gpu.alpha_mode;
        config.present_mode = gpu.present_mode;
        surface.configure(&gpu.device, &config);
        self.canvas = Some(Canvas { surface, config });
        self.stale = true;
        self.fit(gpu);
        true
    }

    /// Larga a GPU: a janela só aceita uma superfície por vez.
    pub fn detach(&mut self) {
        self.canvas = None;
    }

    pub fn is_attached(&self) -> bool {
        self.canvas.is_some()
    }

    /// Recoloca a janela sobre o monitor se ela saiu do lugar: resolução nova,
    /// monitores rearranjados ou o próprio Windows/winit mexendo nela (mudança
    /// de escala). Não ativa nem mostra a janela. `true` se precisou mexer.
    pub fn fit(&mut self, gpu: &Gpu) -> bool {
        let Some(hwnd) = hwnd(&self.window) else { return false };
        let r = self.monitor.rect;
        let wanted = [r.left as i32, r.top as i32, r.right as i32, r.bottom as i32];
        let mut now = RECT::default();
        // SAFETY: o handle é da nossa janela, viva enquanto `self.window` existir.
        unsafe {
            if GetWindowRect(hwnd, &mut now) == 0 || [now.left, now.top, now.right, now.bottom] == wanted {
                return false;
            }
            let [x, y, right, bottom] = wanted;
            SetWindowPos(hwnd, ptr::null_mut(), x, y, right - x, bottom - y, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.resize(gpu);
        true
    }

    /// Liga/desliga a captura do mouse nesta janela (só chama o sistema se mudou).
    pub fn set_hittest(&mut self, on: bool) {
        // Escondida, não mexe: o winit mostraria a janela de novo.
        if !self.hidden && on != self.hittest && self.window.set_cursor_hittest(on).is_ok() {
            self.hittest = on;
        }
    }

    /// Troca o cursor ao pegar e ao soltar.
    pub fn set_holding(&mut self, on: bool) {
        if on == self.holding {
            return;
        }
        self.holding = on;
        if let Some(hwnd) = hwnd(&self.window) {
            let kind = if on { cursors::Kind::GrabDown } else { cursors::Kind::Grab };
            cursors::set(hwnd, Some(kind), self.hittest);
        }
    }

    /// Esconde ou mostra a janela, sem roubar o foco de ninguém.
    ///
    /// Vai direto no Windows porque o `set_visible` do winit mostra com
    /// `SW_SHOW`, que ativa a janela.
    pub fn set_hidden(&mut self, hidden: bool) {
        let Some(hwnd) = hwnd(&self.window) else { return };
        if hidden {
            // Antes de esconder: senão voltaria capturando o mouse.
            self.set_hittest(false);
        }
        self.hidden = hidden;
        // SAFETY: o handle é da nossa janela, viva enquanto `self.window` existir.
        unsafe {
            ShowWindow(hwnd, if hidden { SW_HIDE } else { SW_SHOWNA });
        }
    }

    /// O que está na janela não vale mais (outra posição, outros sheets...).
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    /// A janela mudou de tamanho (ex.: resolução alterada).
    pub fn resize(&mut self, gpu: &Gpu) {
        self.stale = true;
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return; // minimizada
        }
        if let Some(Canvas { surface, config }) = &mut self.canvas {
            (config.width, config.height) = (size.width, size.height);
            surface.configure(&gpu.device, config);
        }
    }

    /// Deixa a janela mostrando a cena. Se ela já mostra (ninguém se mexeu, ou
    /// não há buddies neste monitor), não gasta nada. `false` se não deu para
    /// desenhar agora.
    pub fn render(&mut self, gpu: &Gpu, scene: &Scene) -> bool {
        let area = self.monitor.rect;
        self.next.clear();
        self.next.extend(scene.sprites().iter().filter(|(_, i)| i.touches(area)));
        if !self.stale && self.next == self.shown {
            return true;
        }
        std::mem::swap(&mut self.next, &mut self.shown);
        self.stale = !self.draw(gpu);
        !self.stale
    }

    /// Desenha `shown` e apresenta. `false` se o quadro foi pulado.
    fn draw(&mut self, gpu: &Gpu) -> bool {
        let Some(Canvas { surface, config }) = &self.canvas else { return false };
        let viewport = [config.width as f32, config.height as f32];
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                drop(t);
                self.resize(gpu);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.resize(gpu);
                return false;
            }
            // Timeout, janela oculta ou erro: pula este quadro.
            _ => return false,
        };

        let view = frame.texture.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sprites"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !self.shown.is_empty() {
                pass.set_pipeline(&gpu.pipeline);
            }
            let origin = [self.monitor.rect.left, self.monitor.rect.top];
            let mut bound = None;
            for &(sheet, sprite) in &self.shown {
                if bound != Some(sheet) {
                    let Some(group) = gpu.sheet(sheet) else { continue };
                    pass.set_bind_group(0, group, &[]);
                    bound = Some(sheet);
                }
                pass.set_immediates(0, bytemuck::bytes_of(&Draw { origin, viewport, sprite }));
                pass.draw(0..4, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        gpu.queue.present(frame);
        self.frames += 1;
        true
    }
}
