//! O editor de buddies: criar um a partir de um PNG, ou mudar um de `buddies/`,
//! sem mexer em JSON.
//!
//! [`draft`] é o buddy sendo editado, [`ui`] e [`canvas`] o que aparece, e aqui
//! fica a ligação com a janela ([`Pane`]), os arquivos e o app.

mod canvas;
mod draft;
mod ui;

use std::path::{Path, PathBuf};

use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;

use crate::AppInfo;
use crate::app::UserEvent;
use crate::buddy::Rect;
use crate::config::BuddyKind;
use crate::gpu::Gpu;
use crate::pane::Pane;
use crate::widgets::load_kinds;

use draft::Draft;
use ui::{Panel, Request, SIZE, Tab};

/// Distância mínima das bordas da tela, em pontos.
const MARGIN: f32 = 12.0;

/// O que sobrevive a uma troca de GPU (a janela, não).
pub struct Unfinished {
    draft: Option<Draft>,
    tab: Tab,
    anim: usize,
    corner: [i32; 2],
}

impl Unfinished {
    /// Um ponto que diz em que monitor abrir.
    pub fn point(&self) -> [f32; 2] {
        self.corner.map(|v| v as f32)
    }
}

pub struct Editor {
    pub pane: Pane,
    panel: Panel,
    base: PathBuf,
    /// As pastas dos buddies da lista, na ordem dela.
    folders: Vec<PathBuf>,
}

/// Canto e tamanho da janela, em pixels, no meio de `work`.
fn center(work: Rect, scale: f32) -> ([i32; 2], [f32; 2]) {
    let room = [work.width(), work.height()];
    let size: [f32; 2] = std::array::from_fn(|i| (SIZE[i] * scale).min(room[i] - 2.0 * MARGIN * scale).round());
    let corner = [work.left + (room[0] - size[0]) / 2.0, work.top + (room[1] - size[1]) / 2.0];
    (corner.map(|v| v as i32), size)
}

fn folders(kinds: &[BuddyKind]) -> Vec<PathBuf> {
    kinds.iter().filter_map(|k| k.folder.clone()).collect()
}

impl Editor {
    /// `base` é a pasta que tem `buddies/`; `work` e `scale`, do monitor.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        event_loop: &ActiveEventLoop,
        instance: &wgpu::Instance,
        gpu: &Gpu,
        info: &AppInfo,
        kinds: &[BuddyKind],
        base: &Path,
        back: &mut Option<Unfinished>,
        (work, scale): (Rect, f32),
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (middle, size) = center(work, scale);
        let corner = back.as_ref().map_or(middle, |b| b.corner);
        let title = format!("{}: editor", info.name);
        let pane = Pane::open(event_loop, instance, gpu, (&title, info.icon_resource), corner, size)?;
        let mut panel = Panel::new(load_kinds(&pane.ctx, kinds), None);
        if let Some(back) = back.take() {
            (panel.draft, panel.tab, panel.anim) = (back.draft, back.tab, back.anim);
        }
        let mut editor = Self { pane, panel, base: base.to_path_buf(), folders: folders(kinds) };
        editor.paint(gpu);
        editor.pane.show();
        Ok(editor)
    }

    /// Fecha guardando o que estava sendo feito.
    pub fn suspend(self) -> Unfinished {
        let corner = self.pane.corner();
        Unfinished { draft: self.panel.draft, tab: self.panel.tab, anim: self.panel.anim, corner }
    }

    pub fn set_kinds(&mut self, kinds: &[BuddyKind]) {
        self.panel.kinds = load_kinds(&self.pane.ctx, kinds);
        self.folders = folders(kinds);
        self.pane.request_redraw();
    }

    /// Trata um evento da janela. Devolve o que o app precisa fazer.
    pub fn on_event(&mut self, gpu: Option<&Gpu>, event: &WindowEvent) -> Vec<UserEvent> {
        match event {
            WindowEvent::CloseRequested if self.panel.ask_close() => return vec![UserEvent::CloseEditor],
            WindowEvent::CloseRequested => self.pane.request_redraw(),
            WindowEvent::DroppedFile(path) if !is(path, "zip") => self.take_image(path),
            _ => {}
        }
        let Some(gpu) = gpu.filter(|g| !g.is_lost()) else { return Vec::new() };
        if self.pane.on_event(gpu, event) {
            return self.paint(gpu);
        }
        match event {
            WindowEvent::DroppedFile(path) if is(path, "zip") => vec![UserEvent::InstallPack(path.clone())],
            _ => Vec::new(),
        }
    }

    /// Começa um buddy com esta imagem, ou troca a do que está aberto.
    pub fn take_image(&mut self, path: &Path) {
        let result = match &mut self.panel.draft {
            Some(draft) => draft.set_image(path).map(|()| self.panel.refresh_sheet()),
            None => Draft::from_image(path).map(|draft| self.panel.set_draft(Some(draft))),
        };
        self.tell(result.map(|()| String::new()));
    }

    /// Mostra o resultado no rodapé.
    pub fn tell(&mut self, result: Result<String, String>) {
        self.panel.note = match result {
            Ok(text) if text.is_empty() => None,
            Ok(text) => Some((text, false)),
            Err(text) => Some((text, true)),
        };
        self.pane.request_redraw();
    }

    fn paint(&mut self, gpu: &Gpu) -> Vec<UserEvent> {
        let mut requests = Vec::new();
        self.pane.paint(gpu, |ui| {
            requests.clear();
            self.panel.show(ui, &mut requests);
        });
        self.pane.drag(requests.contains(&Request::Drag));
        requests.into_iter().filter_map(|request| self.handle(request)).collect()
    }

    fn handle(&mut self, request: Request) -> Option<UserEvent> {
        match request {
            Request::Drag => {}
            Request::Close => return Some(UserEvent::CloseEditor),
            Request::PickImage => return Some(UserEvent::PickImage),
            Request::Leave => {
                self.panel.set_draft(None);
                self.pane.request_redraw();
            }
            Request::Edit(index) => {
                let result = Draft::from_folder(self.folders.get(index)?);
                let result = result.map(|draft| self.panel.set_draft(Some(draft)));
                self.tell(result.map(|()| String::new()));
            }
            Request::Save => {
                let result = self.panel.draft.as_mut()?.save(&self.base);
                let saved = result.as_ref().ok().cloned();
                self.tell(result.as_ref().map_err(Clone::clone).map(|folder| {
                    tf!("Salvo em {}", "Saved to {}", folder.strip_prefix(&self.base).unwrap_or(folder).display())
                }));
                return saved.map(UserEvent::BuddySaved);
            }
            Request::Export => return self.panel.draft.as_ref()?.folder.clone().map(UserEvent::PickExport),
        }
        None
    }
}

fn is(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

#[cfg(test)]
mod tests;
