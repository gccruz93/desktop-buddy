//! Janela de configurações, aberta pelo ícone da bandeja.
//!
//! O conteúdo é montado por [`ui`], numa [`Pane`].

mod ui;

use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};

use crate::AppInfo;
use crate::app::UserEvent;
use crate::buddy::Rect;
use crate::config::{AppConfig, BuddyKind, SecsRange};
use crate::gpu::Gpu;
use crate::pane::Pane;
use crate::widgets::load_kinds;

pub use ui::{Message, Tab, View};
use ui::{Panel, Request, SIZE};

/// Distância das bordas da tela e do ícone, em pontos.
const MARGIN: f32 = 12.0;

/// Onde abrir.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// Perto do ícone da bandeja que está neste ponto.
    Near([f32; 2]),
    /// Onde estava, com a mesma aba (a GPU reiniciou).
    Back([i32; 2], Tab),
}

impl Place {
    /// Um ponto que diz em que monitor abrir.
    pub fn point(self) -> [f32; 2] {
        match self {
            Self::Near(p) => p,
            Self::Back([x, y], _) => [x as f32, y as f32],
        }
    }
}

pub struct Settings {
    pub pane: Pane,
    panel: Panel,
    view: View,
}

/// Tamanho e canto da janela, em pixels, para caber em `work` acima do ícone.
fn fit(anchor: [f32; 2], work: Rect, scale: f32) -> ([f32; 2], [f32; 2]) {
    let margin = MARGIN * scale;
    let size = [
        (SIZE[0] * scale).min(work.width() - 2.0 * margin).round(),
        (SIZE[1] * scale).min(work.height() - 2.0 * margin).round(),
    ];
    let x = (anchor[0] - size[0] / 2.0).min(work.right - margin - size[0]).max(work.left + margin);
    let y = (anchor[1] - margin - size[1]).min(work.bottom - margin - size[1]).max(work.top + margin);
    ([x.round(), y.round()], size)
}

impl Settings {
    /// `work` e `scale` são do monitor em que ela abre.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        event_loop: &ActiveEventLoop,
        instance: &wgpu::Instance,
        gpu: &Gpu,
        info: &AppInfo,
        kinds: &[BuddyKind],
        view: View,
        place: Place,
        (work, scale): (Rect, f32),
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (near, size) = fit(place.point(), work, scale);
        let (corner, tab) = match place {
            Place::Near(_) => (near.map(|v| v as i32), Tab::default()),
            Place::Back(corner, tab) => (corner, tab),
        };
        let pane = Pane::open(event_loop, instance, gpu, (info.name, info.icon_resource), corner, size)?;
        let life = view.config.lifetime.or(AppConfig::default().lifetime);
        let panel = Panel {
            tab,
            kinds: load_kinds(&pane.ctx, kinds),
            name: info.name,
            version: info.version,
            hide: info.hide,
            search: String::new(),
            open: None,
            find_map: true,
            life: life.unwrap_or(SecsRange { min: 60.0, max: 180.0 }),
        };
        let mut settings = Self { pane, panel, view };
        // Já aparece pronta, sem piscar vazia.
        settings.paint(gpu);
        settings.pane.show();
        Ok(settings)
    }

    /// Para reabrir igual.
    pub fn place(&self) -> Place {
        Place::Back(self.pane.corner(), self.panel.tab)
    }

    /// Mostra o estado novo do app, se mudou.
    pub fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            self.pane.request_redraw();
        }
    }

    pub fn set_kinds(&mut self, kinds: &[BuddyKind]) {
        self.panel.kinds = load_kinds(&self.pane.ctx, kinds);
        self.pane.request_redraw();
    }

    /// Trata um evento da janela. Devolve o que o usuário pediu.
    pub fn on_event(&mut self, gpu: Option<&Gpu>, event: &WindowEvent) -> Vec<UserEvent> {
        let escape = matches!(
            event,
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            }
        );
        if escape || matches!(event, WindowEvent::CloseRequested) {
            return vec![UserEvent::CloseSettings];
        }
        // Sem GPU ela espera: o app a reabre quando houver outra.
        let Some(gpu) = gpu.filter(|g| !g.is_lost()) else { return Vec::new() };
        if self.pane.on_event(gpu, event) {
            return self.paint(gpu);
        }
        match event {
            // Soltar um pacote em qualquer aba instala.
            WindowEvent::DroppedFile(path) => vec![UserEvent::InstallPack(path.clone())],
            _ => Vec::new(),
        }
    }

    /// Monta e desenha a janela, e trata o que foi clicado nela.
    fn paint(&mut self, gpu: &Gpu) -> Vec<UserEvent> {
        let mut requests = Vec::new();
        self.pane.paint(gpu, |ui| {
            requests.clear();
            self.panel.show(ui, &self.view, &mut requests);
        });
        let mut events = Vec::new();
        let mut dragging = false;
        for request in requests {
            match request {
                Request::App(event) => events.push(event),
                Request::Close => events.push(UserEvent::CloseSettings),
                Request::Drag => dragging = true,
            }
        }
        self.pane.drag(dragging);
        events
    }
}

#[cfg(test)]
mod tests;
