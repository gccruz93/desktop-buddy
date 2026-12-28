//! O que aparece na janela do editor. Mexe só no rascunho ([`Draft`]); o que
//! passa disso (gravar, abrir arquivos, fechar) volta como [`Request`].

use egui::{
    Align2, Key, Mesh, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    UiBuilder, Vec2, pos2, vec2,
};

use super::canvas::{self, COLORS, Grab, Sheet};
use super::draft::{ANIMS, Draft, anim_name};
use crate::config::{Anchor, Climb, Facing, Feet, Head, Reaction, Sleep};
use crate::debug;
use crate::widgets::*;

/// Tamanho da janela, em pontos.
pub const SIZE: [f32; 2] = [980.0, 690.0];

const TABS_HEIGHT: f32 = 40.0;
const FOOTER_HEIGHT: f32 = 58.0;
const SIDE_WIDTH: f32 = 348.0;
const MARGIN: f32 = 16.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// O botão do mouse desceu na barra de título, ou continua nela.
    Drag,
    /// Fechar, sem mais perguntas.
    Close,
    /// Voltar ao começo, largando o rascunho.
    Leave,
    PickImage,
    /// Editar o buddy desta posição da lista.
    Edit(usize),
    Save,
    Export,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Frames,
    Area,
    Manner,
}

impl Tab {
    fn all() -> [(Tab, &'static str); 3] {
        [
            (Tab::Frames, t!("1. Quadros", "1. Frames")),
            (Tab::Area, t!("2. Área clicável", "2. Clickable area")),
            (Tab::Manner, t!("3. Jeito", "3. Manner")),
        ]
    }
}

/// O que se via por último em cada lugar.
pub struct Panel {
    /// Os buddies que dá para editar.
    pub kinds: Vec<Kind>,
    pub draft: Option<Draft>,
    pub tab: Tab,
    /// A animação escolhida.
    pub anim: usize,
    /// O quadro parado na aba da área, ou a animação rodando.
    still: Option<u32>,
    /// Pixels da tela por pixel do sheet; `None` = o que couber.
    zoom: Option<f32>,
    grab: Option<Grab>,
    /// Perguntando antes de perder o que mudou: para onde ia.
    leaving: Option<Request>,
    /// A última coisa que aconteceu, no rodapé (`true` = deu errado).
    pub note: Option<(String, bool)>,
    /// O sheet na GPU; some quando a imagem muda.
    sheet: Option<TextureHandle>,
    checker: Option<TextureHandle>,
    /// Um campo estava com o foco: o Esc é para ele.
    typing: bool,
}

impl Panel {
    pub fn new(kinds: Vec<Kind>, draft: Option<Draft>) -> Self {
        Self {
            kinds,
            draft,
            tab: Tab::default(),
            anim: 0,
            still: None,
            zoom: None,
            grab: None,
            leaving: None,
            note: None,
            sheet: None,
            checker: None,
            typing: false,
        }
    }

    /// Outro rascunho, ou nenhum.
    pub fn set_draft(&mut self, draft: Option<Draft>) {
        *self = Self { checker: self.checker.take(), ..Self::new(std::mem::take(&mut self.kinds), draft) };
    }

    /// A imagem do rascunho é outra.
    pub fn refresh_sheet(&mut self) {
        (self.sheet, self.zoom, self.still, self.grab) = (None, None, None, None);
    }

    fn changed(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::changed)
    }

    /// Faz `request` já, ou pergunta antes se algo se perderia.
    fn leave(&mut self, request: Request, requests: &mut Vec<Request>) {
        if self.changed() {
            self.leaving = Some(request);
        } else {
            requests.push(request);
        }
    }

    /// O Windows pediu para fechar.
    pub fn ask_close(&mut self) -> bool {
        let mut requests = Vec::new();
        self.leave(Request::Close, &mut requests);
        !requests.is_empty()
    }

    /// Monta a janela inteira em `ui`.
    pub fn show(&mut self, ui: &mut Ui, requests: &mut Vec<Request>) {
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, colors().background);
        let (title, rest) = area.split_top_bottom_at_y(area.top() + theme().title_height);
        let (drag, close) = title_bar(ui, title, self.kinds.first(), t!("Editor de buddies", "Buddy editor"));
        if drag {
            requests.push(Request::Drag);
        }
        let escape = !self.typing && ui.input(|i| i.key_pressed(Key::Escape));
        self.typing = ui.memory(|m| m.focused().is_some());
        if escape && self.leaving.take().is_none() || close {
            self.leave(Request::Close, requests);
        }

        if self.draft.is_none() {
            self.start(ui, rest.shrink(MARGIN + 8.0), requests);
        } else {
            let (tabs, rest) = rest.split_top_bottom_at_y(rest.top() + TABS_HEIGHT);
            let (body, footer) = rest.split_top_bottom_at_y(rest.bottom() - FOOTER_HEIGHT);
            self.tabs(ui, tabs);
            self.footer(ui, footer, requests);
            self.body(ui, body, requests);
        }
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            let text = if self.draft.is_some() {
                t!("Solte para trocar a imagem", "Drop to replace the image")
            } else {
                t!("Solte para começar", "Drop to start")
            };
            drop_hint(ui, rest, text);
        }
    }

    // ---- começo ----

    fn start(&mut self, ui: &mut Ui, area: Rect, requests: &mut Vec<Request>) {
        let mut ui = ui.new_child(UiBuilder::new().id_salt("começo").max_rect(area));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::hover());
        ui.painter().rect_filled(rect, 10.0, colors().card);
        dashed(ui, rect.shrink(1.0), colors().switch_off);
        let c = rect.center();
        let text = |y: f32, text: &str, font, color| {
            ui.painter().text(c + vec2(0.0, y), Align2::CENTER_CENTER, text, font, color);
        };
        text(-58.0, t!("Arraste um PNG para cá", "Drag a PNG here"), semibold(20.0), colors().ink);
        text(
            -28.0,
            t!(
                "Uma animação por linha, com quadros do mesmo tamanho lado a lado",
                "One animation per row, with same-size frames side by side"
            ),
            font(14.0),
            colors().muted,
        );
        let button = Rect::from_center_size(c + vec2(0.0, 24.0), vec2(190.0, 38.0));
        if button_in(ui, button, t!("Escolher imagem", "Choose image"), Look::Main, true) {
            requests.push(Request::PickImage);
        }
        if let Some((note, failed)) = &self.note {
            text(74.0, note, font(14.0), if *failed { colors().danger } else { colors().accent_dark });
        }
        if self.kinds.is_empty() {
            return;
        }
        ui.add_space(GAP + 6.0);
        heading(ui, t!("Ou edite um dos seus", "Or edit one of yours"));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            const COLUMNS: usize = 7;
            for (line, kinds) in self.kinds.chunks(COLUMNS).enumerate() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 10.0, 98.0), Sense::hover());
                for (i, kind) in kinds.iter().enumerate() {
                    let index = line * COLUMNS + i;
                    if tile(ui, cell(rect, i, COLUMNS), kind, index, true, true) {
                        requests.push(Request::Edit(index));
                    }
                }
                ui.add_space(SMALL_GAP);
            }
        });
    }

    // ---- moldura ----

    fn tabs(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, colors().line));
        let mut left = rect.left() + 14.0;
        for (tab, name) in Tab::all() {
            let on = self.tab == tab;
            let width = ui.painter().layout_no_wrap(name.to_owned(), semibold(14.0), colors().ink).size().x + 24.0;
            let place = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
            left = place.right() + 4.0;
            let response = hot(ui, place, name, true);
            let ink = if on || response.hovered() { colors().ink } else { colors().muted };
            let font = if on { semibold(14.0) } else { font(14.0) };
            ui.painter().text(place.center(), Align2::CENTER_CENTER, name, font, ink);
            if on {
                ui.painter().rect_filled(place.with_min_y(place.bottom() - 3.0), 0.0, colors().accent);
            }
            focus_ring(ui, &response, place.shrink2(vec2(4.0, 6.0)), 4.0);
            if response.clicked() {
                (self.tab, self.grab) = (tab, None);
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui, rect: Rect, requests: &mut Vec<Request>) {
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, colors().line));
        let Some(draft) = &self.draft else { return };
        let inner = rect.shrink2(vec2(MARGIN, 10.0));
        // Da direita para a esquerda.
        let mut right = inner.right();
        let mut button = |ui: &Ui, text: &str, width: f32, look: Look, enabled: bool| {
            let place = Rect::from_min_max(pos2(right - width, inner.top()), pos2(right, inner.bottom()));
            right = place.left() - SMALL_GAP;
            button_in(ui, place, text, look, enabled)
        };
        let (text, color);
        if let Some(leaving) = self.leaving.clone() {
            if button(ui, t!("Continuar editando", "Keep editing"), 170.0, Look::Main, true) {
                self.leaving = None;
            }
            if button(ui, t!("Descartar", "Discard"), 110.0, Look::Plain, true) {
                requests.push(leaving);
            }
            (text, color) = (
                t!("O que você mudou ainda não foi salvo.", "Your changes have not been saved yet.").to_owned(),
                colors().ink,
            );
        } else {
            let (problem, changed) = (draft.problem(), draft.changed());
            let saved = draft.folder.is_some();
            if button(ui, t!("Salvar", "Save"), 110.0, Look::Main, problem.is_none() && changed) {
                requests.push(Request::Save);
            }
            // O pacote sai do que está na pasta: primeiro salvar.
            if button(ui, "Exportar .zip", 130.0, Look::Plain, saved && !changed) {
                requests.push(Request::Export);
            }
            if button(ui, t!("Outro buddy", "Another buddy"), 120.0, Look::Plain, true) {
                self.leave(Request::Leave, requests);
            }
            (text, color) = match (&self.note, problem) {
                (Some((note, true)), _) => (note.clone(), colors().danger),
                (_, Some(problem)) => (problem, colors().danger),
                (Some((note, false)), None) if !changed => (note.clone(), colors().accent_dark),
                _ if changed => (t!("Mudanças ainda não salvas", "Unsaved changes").to_owned(), colors().muted),
                _ => (String::new(), colors().muted),
            };
        }
        let mut job = egui::text::LayoutJob::simple(text, font(13.0), color, right - inner.left() - 12.0);
        job.wrap.max_rows = 2;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(inner.left_center() - vec2(0.0, galley.size().y / 2.0), galley, color);
    }

    fn body(&mut self, ui: &mut Ui, rect: Rect, requests: &mut Vec<Request>) {
        let (left, side) = rect.split_left_right_at_x(rect.right() - SIDE_WIDTH);
        ui.painter().vline(side.left(), side.y_range(), Stroke::new(1.0, colors().line));
        let Some(draft) = &mut self.draft else { return };
        let texture = self.sheet.get_or_insert_with(|| {
            let (w, h) = draft.sheet.dimensions();
            ui.ctx().load_texture("sheet", piece(&draft.sheet, [0, 0, w, h]), TextureOptions::NEAREST)
        });
        let checker = self.checker.get_or_insert_with(|| {
            let (a, b) = (egui::Color32::from_gray(0xf2), egui::Color32::from_gray(0xe2));
            let image = egui::ColorImage::new([2, 2], vec![a, b, b, a]);
            ui.ctx().load_texture("xadrez", image, TextureOptions::NEAREST_REPEAT)
        });
        let sheet = Sheet { texture: texture.clone(), checker: checker.clone() };
        let work = left.shrink(MARGIN);

        let mut child = ui.new_child(UiBuilder::new().id_salt("lado").max_rect(side));
        let id = ("lado", self.tab as usize);
        ScrollArea::vertical().id_salt(id).auto_shrink(false).show(&mut child, |ui| {
            egui::Frame::new().inner_margin(MARGIN).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                match self.tab {
                    Tab::Frames => self.frames_side(ui, &sheet, requests),
                    Tab::Area => self.area_side(ui),
                    Tab::Manner => self.manner_side(ui),
                }
            });
        });

        let mut child = ui.new_child(UiBuilder::new().id_salt(("tela", self.tab as usize)).max_rect(work));
        match self.tab {
            Tab::Frames => self.frames_canvas(&mut child, work, &sheet),
            Tab::Area => self.area_canvas(&mut child, work, &sheet),
            Tab::Manner => self.manner_canvas(&mut child, work, &sheet),
        }
    }

    // ---- 1. quadros ----

    fn frames_canvas(&mut self, ui: &mut Ui, area: Rect, sheet: &Sheet) {
        let Some(draft) = &mut self.draft else { return };
        let (area, bar) = area.split_top_bottom_at_y(area.bottom() - 40.0);
        let fit = canvas::fit(ui, vec2(draft.sheet.width() as f32, draft.sheet.height() as f32), area.size());
        let zoom = self.zoom.unwrap_or(fit);
        canvas::sheet(ui, area, sheet, draft, &mut self.anim, zoom);

        let bar = bar.with_min_y(bar.top() + 10.0);
        let hint = tf!(
            "Arraste sobre os quadros de \"{}\" para marcá-los",
            "Drag over the frames of \"{}\" to mark them",
            anim_name(self.anim)
        );
        ui.painter().text(bar.left_center(), Align2::LEFT_CENTER, hint, font(13.0), colors().muted);
        let mut place = Rect::from_min_max(pos2(bar.right() - 30.0, bar.top()), bar.max);
        let steps = [("+", 2.0), ("−", 0.5)];
        for (text, factor) in steps {
            if button_in(ui, place, text, Look::Plain, true) {
                self.zoom = Some((zoom * factor).clamp(fit.min(1.0), 32.0));
            }
            place = place.translate(vec2(-38.0, 0.0));
        }
        let place = Rect::from_min_max(pos2(place.right() - 70.0, bar.top()), place.max);
        if button_in(ui, place, t!("Ajustar", "Fit"), Look::Plain, self.zoom.is_some()) {
            self.zoom = None;
        }
    }

    fn frames_side(&mut self, ui: &mut Ui, sheet: &Sheet, requests: &mut Vec<Request>) {
        let Some(draft) = &mut self.draft else { return };
        // Nome e prévia.
        let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
        let preview = Rect::from_min_size(top.min, Vec2::splat(104.0));
        sheet.background(ui, preview, 8.0);
        let shown = draft.shown(self.anim);
        let frame = canvas::playing(ui, shown);
        sheet.frame(ui, draft, [shown.start + frame, shown.row], canvas::centered(ui, draft, preview.shrink(6.0)));
        ui.painter().rect_stroke(preview, 8.0, Stroke::new(1.0, colors().line), StrokeKind::Inside);

        let right = top.with_min_x(preview.right() + 14.0);
        ui.painter().text(right.min, Align2::LEFT_TOP, t!("Nome", "Name"), semibold(13.0), colors().ink);
        let field = Rect::from_min_size(right.min + vec2(0.0, 20.0), vec2(right.width(), 32.0));
        let edit = egui::TextEdit::singleline(&mut draft.def.name)
            .font(font(14.0))
            .char_limit(40)
            .margin(vec2(9.0, 7.0))
            .hint_text(t!("Como ele se chama?", "What is its name?"));
        // Numa área à parte: o campo não mexe no lugar do que vem depois.
        ui.new_child(UiBuilder::new().id_salt("nome").max_rect(field)).add_sized(field.size(), edit);
        let button = Rect::from_min_size(right.min + vec2(0.0, 66.0), vec2(right.width(), 34.0));
        if button_in(ui, button, t!("Trocar imagem", "Replace image"), Look::Plain, true) {
            requests.push(Request::PickImage);
        }
        ui.add_space(GAP);

        heading(ui, t!("Tamanho do quadro", "Frame size"));
        let mut detect = false;
        let ([mut w, mut h], [cols, rows]) = (draft.frame(), draft.grid());
        card(ui, |ui| {
            let detail = tf!("{cols} x {rows} quadros na imagem", "{cols} x {rows} frames in the image");
            let mut changed = false;
            row(ui, t!("Largura x altura", "Width x height"), &detail, |ui| {
                changed |= number(ui, &mut h, 1..=draft.sheet.height(), 0.2, " px");
                changed |= number(ui, &mut w, 1..=draft.sheet.width(), 0.2, " px");
            });
            if changed {
                draft.resize([w, h]);
            }
            row(ui, t!("Olha para", "Faces"), "", |ui| {
                ui.allocate_ui(vec2(170.0, 30.0), |ui| {
                    let options = [(t!("Esquerda", "Left"), Facing::Left), (t!("Direita", "Right"), Facing::Right)];
                    choice(ui, &options, &mut draft.def.frames.facing);
                });
            });
        });
        ui.add_space(SMALL_GAP);
        if buttons(ui, &[(t!("Detectar quadros de novo", "Detect frames again"), Look::Plain, true)]).is_some() {
            detect = true;
        }
        if detect {
            draft.detect();
        }
        ui.add_space(GAP);

        heading(ui, t!("Animações", "Animations"));
        card(ui, |ui| {
            for i in 0..ANIMS.len() {
                anim_row(ui, draft, &mut self.anim, i);
            }
        });
        ui.add_space(GAP);

        let i = self.anim;
        let Some(mut anim) = draft.anim(i) else { return };
        heading(ui, &tf!("Quadros de \"{}\"", "Frames of \"{}\"", anim_name(i)));
        card(ui, |ui| {
            let old = anim;
            row(ui, t!("Velocidade", "Speed"), "", |ui| _ = number(ui, &mut anim.fps, 0.1..=60.0, 0.05, " fps"));
            // Na tela a contagem começa em 1.
            let (mut line, mut first) = (anim.row + 1, anim.start + 1);
            row(ui, t!("Linha", "Row"), "", |ui| _ = number(ui, &mut line, 1..=rows.max(1), 0.05, ""));
            row(ui, t!("Primeiro quadro", "First frame"), "", |ui| {
                _ = number(ui, &mut first, 1..=cols.max(1), 0.05, "")
            });
            row(ui, t!("Quantos quadros", "Frame count"), "", |ui| {
                _ = number(ui, &mut anim.count, 1..=cols.max(1), 0.05, "")
            });
            (anim.row, anim.start) = (line - 1, first - 1);
            let mut repeats = !anim.once;
            toggle(
                ui,
                t!("Repetir", "Loop"),
                t!("Desligado, para no último quadro", "When off, stops on the last frame"),
                &mut repeats,
            );
            anim.once = !repeats;
            if anim != old {
                draft.set_anim(i, anim);
            }
        });
    }

    // ---- 2. área clicável ----

    /// O quadro à mostra na aba da área e na do jeito.
    fn pose(&self, ui: &Ui, draft: &Draft) -> [u32; 2] {
        let anim = draft.shown(self.anim);
        let i = self.still.map_or_else(|| canvas::playing(ui, anim), |i| i % anim.count.max(1));
        [anim.start + i, anim.row]
    }

    fn area_canvas(&mut self, ui: &mut Ui, area: Rect, sheet: &Sheet) {
        let Some(draft) = &self.draft else { return };
        let pose = self.pose(ui, draft);
        let Some(draft) = &mut self.draft else { return };
        sheet.background(ui, area, 8.0);
        // Folga em volta, para a pílula poder passar do quadro.
        let frame = canvas::centered(ui, draft, area.shrink2(area.size() * 0.2));
        sheet.frame(ui, draft, pose, frame);
        ui.painter().rect_stroke(frame, 0.0, Stroke::new(1.0, colors().switch_off), StrokeKind::Outside);
        if draft.def.hitbox.is_some() {
            canvas::hitbox(ui, area, frame, draft, &mut self.grab);
        } else if pose[0] < draft.grid()[0] && pose[1] < draft.grid()[1] {
            let [w, h] = draft.frame();
            let part = image::imageops::crop_imm(&draft.sheet, pose[0] * w, pose[1] * h, w, h).to_image();
            let image = piece(&debug::silhouette(&part, [w, h]), [0, 0, w, h]);
            let id = ui.scope_id().with("silhueta");
            let texture = ui.ctx().load_texture_cached("silhueta", id, image, TextureOptions::NEAREST);
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(texture.id(), frame, whole, egui::Color32::WHITE);
        }
    }

    fn area_side(&mut self, ui: &mut Ui) {
        let Some(draft) = &mut self.draft else { return };
        heading(ui, t!("Onde dá para clicar nele", "Where it can be clicked"));
        let mut pill = draft.def.hitbox.is_some();
        if choice(ui, &[(t!("No desenho", "On the drawing"), false), (t!("Numa pílula", "In a pill"), true)], &mut pill)
        {
            draft.def.hitbox = pill.then(|| draft.snug_hitbox());
        }
        ui.add_space(SMALL_GAP);
        let text = if pill {
            t!(
                "Arraste a pílula ou os pontos dela. Ela vale para todas as animações e pode passar do quadro.",
                "Drag the pill or its handles. It applies to every animation and may go past the frame."
            )
        } else {
            t!(
                "Conta só o que está pintado. Para um buddy pequeno, fino ou cheio de pontas, use uma pílula.",
                "Only painted pixels count. For a small, thin or spiky buddy, use a pill."
            )
        };
        ui.label(egui::RichText::new(text).font(font(13.0)).color(colors().muted));
        ui.add_space(GAP);
        if let Some(mut h) = draft.def.hitbox {
            let old = h;
            card(ui, |ui| {
                let far = 2.0 * draft.frame().into_iter().max().unwrap_or(1) as f32;
                row(ui, t!("Posição", "Position"), "", |ui| {
                    number(ui, &mut h.y, -far..=far, 0.1, " px");
                    number(ui, &mut h.x, -far..=far, 0.1, " px");
                });
                row(ui, t!("Largura x altura", "Width x height"), "", |ui| {
                    number(ui, &mut h.height, 1.0..=2.0 * far, 0.1, " px");
                    number(ui, &mut h.width, 1.0..=2.0 * far, 0.1, " px");
                });
            });
            ui.add_space(SMALL_GAP);
            if buttons(ui, &[(t!("Ajustar ao desenho", "Fit to the drawing"), Look::Plain, true)]).is_some() {
                h = draft.snug_hitbox();
            }
            if h != old {
                draft.def.hitbox = Some(h);
            }
            ui.add_space(GAP);
        }

        heading(ui, t!("Conferir em", "Check on"));
        card(ui, |ui| {
            for (i, name) in (0..ANIMS.len()).map(|i| (i, anim_name(i))) {
                if draft.anim(i).is_none() {
                    continue;
                }
                let rect = row_rect(ui, "", "");
                let response = hot(ui, rect.expand2(vec2(14.0, 0.0)), name, true);
                mark_row(ui, rect, i, self.anim == i, response.hovered());
                if response.clicked() {
                    (self.anim, self.still) = (i, self.still.map(|_| 0));
                }
            }
            let mut moving = self.still.is_none();
            toggle(ui, t!("Animar", "Animate"), "", &mut moving);
            if moving != self.still.is_none() {
                self.still = (!moving).then_some(0);
            }
            if let Some(still) = &mut self.still {
                let count = draft.shown(self.anim).count.max(1);
                *still %= count;
                row(ui, t!("Quadro", "Frame"), "", |ui| {
                    let text = tf!("{} de {count}", "{} of {count}", *still + 1);
                    match stepper(ui, "quadro", &text, count > 1, count > 1) {
                        Some(true) => *still = (*still + 1) % count,
                        Some(false) => *still = (*still + count - 1) % count,
                        None => {}
                    }
                });
            }
        });
    }

    // ---- 3. jeito ----

    fn manner_canvas(&mut self, ui: &mut Ui, area: Rect, sheet: &Sheet) {
        let Some(draft) = &mut self.draft else { return };
        let (stage, head) = area.split_top_bottom_at_y(area.top() + area.height() * 0.6);
        let stage = stage.with_max_y(stage.bottom() - SMALL_GAP);
        sheet.background(ui, stage, 8.0);
        walk(ui, stage, sheet, draft);
        ui.painter().rect_stroke(stage, 8.0, Stroke::new(1.0, colors().line), StrokeKind::Inside);
        let corner = stage.min + vec2(12.0, 10.0);
        ui.painter().text(
            corner,
            Align2::LEFT_TOP,
            t!("No tamanho e na velocidade de verdade", "At its real size and speed"),
            font(13.0),
            colors().muted,
        );

        let head = head.with_min_y(head.top() + SMALL_GAP);
        sheet.background(ui, head, 8.0);
        let still = draft.shown(1);
        let frame = canvas::centered(ui, draft, head.shrink(14.0));
        sheet.frame(ui, draft, [still.start, still.row], frame);
        canvas::points(ui, frame, [still.start, still.row], draft);
        ui.painter().rect_stroke(head, 8.0, Stroke::new(1.0, colors().line), StrokeKind::Inside);
        let corner = head.min + vec2(12.0, 10.0);
        let marked = draft.def.feet.is_some() || draft.def.head.is_some();
        let text = if marked {
            t!("Arraste os pontos até os pés e a cabeça", "Drag the dots to the feet and the head")
        } else {
            t!("Pés e cabeça", "Feet and head")
        };
        ui.painter().text(corner, Align2::LEFT_TOP, text, font(13.0), colors().muted);
    }

    fn manner_side(&mut self, ui: &mut Ui) {
        let Some(draft) = &mut self.draft else { return };
        let still = draft.shown(1);
        let head = draft.head([still.start, still.row]);
        let def = &mut draft.def;
        heading(ui, t!("Onde anda", "Where it walks"));
        let borders = [
            (t!("Chão", "Floor"), Anchor::Bottom),
            (t!("Teto", "Ceiling"), Anchor::Top),
            (t!("Esquerda", "Left"), Anchor::Left),
            (t!("Direita", "Right"), Anchor::Right),
        ];
        choice(ui, &borders, &mut def.anchor);
        ui.add_space(GAP);

        heading(ui, t!("Corpo e passo", "Body and pace"));
        card(ui, |ui| {
            row(ui, t!("Ampliação", "Scale"), "", |ui| _ = number(ui, &mut def.scale, 0.1..=16.0, 0.02, "x"));
            row(ui, t!("Velocidade", "Speed"), "", |ui| _ = number(ui, &mut def.speed, 0.0..=1000.0, 1.0, " px/s"));
            row(ui, t!("Passos até parar", "Steps until it stops"), "", |ui| {
                // Uma ponta leva a outra junto.
                if number(ui, &mut def.steps.max, 1..=100, 0.05, "") {
                    def.steps.min = def.steps.min.min(def.steps.max);
                }
                if number(ui, &mut def.steps.min, 1..=100, 0.05, "") {
                    def.steps.max = def.steps.max.max(def.steps.min);
                }
            });
            row(ui, t!("Distância da borda", "Distance from the edge"), "", |ui| {
                _ = number(ui, &mut def.padding, 0.0..=1000.0, 0.5, " px")
            });
            let (w, h) = (def.frames.width as f32, def.frames.height as f32);
            let mut centered = def.feet.is_none();
            toggle(
                ui,
                t!("Pés no meio da base", "Feet at the middle of the base"),
                t!("O ponto que toca a borda", "The point that touches the edge"),
                &mut centered,
            );
            if centered != def.feet.is_none() {
                def.feet = (!centered).then_some(Feet { x: (w / 2.0).floor(), y: h });
            }
            let mut centered = def.head.is_none();
            toggle(
                ui,
                t!("Cabeça no meio do quadro", "Head at the middle of the frame"),
                t!("Onde ficam chapéus e balões", "Where hats and balloons go"),
                &mut centered,
            );
            if centered != def.head.is_none() {
                def.head = (!centered).then_some(Head { x: head[0].floor(), y: Some(head[1]) });
            }
            if let Some(marked) = &mut def.head {
                let mut follows = marked.y.is_none();
                toggle(
                    ui,
                    t!("Altura da cabeça pelo desenho", "Head height from the drawing"),
                    t!("Acompanha cada quadro", "Follows each frame"),
                    &mut follows,
                );
                if follows != marked.y.is_none() {
                    marked.y = (!follows).then_some(head[1]);
                }
            }
        });
        ui.add_space(GAP);

        heading(ui, t!("Sono", "Sleep"));
        card(ui, |ui| {
            let mut sleeps = def.sleep.chance > 0.0;
            toggle(ui, t!("Dorme de vez em quando", "Sleeps now and then"), "", &mut sleeps);
            if sleeps != (def.sleep.chance > 0.0) {
                def.sleep.chance = if sleeps { Sleep::default().chance } else { 0.0 };
            }
            if sleeps {
                percent(ui, t!("Chance a cada parada", "Chance at each stop"), &mut def.sleep.chance);
                row(ui, t!("Dorme por", "Sleeps for"), "", |ui| {
                    if number(ui, &mut def.sleep.max, 1.0..=3600.0, 0.2, " s") {
                        def.sleep.min = def.sleep.min.min(def.sleep.max);
                    }
                    if number(ui, &mut def.sleep.min, 1.0..=3600.0, 0.2, " s") {
                        def.sleep.max = def.sleep.max.max(def.sleep.min);
                    }
                });
                toggle(
                    ui,
                    t!("Balão \"zzz\"", "\"zzz\" balloon"),
                    t!("Desligue se o desenho já tem um", "Turn off if the drawing already has one"),
                    &mut def.sleep.zzz,
                );
            }
        });
        ui.add_space(GAP);

        heading(ui, t!("Com o cursor por perto", "When the cursor is near"));
        let reactions = [
            (t!("Olha", "Looks"), Reaction::Look),
            (t!("Vai até ele", "Comes over"), Reaction::Approach),
            (t!("Foge", "Runs away"), Reaction::Flee),
            (t!("Nada", "Nothing"), Reaction::Ignore),
        ];
        choice(ui, &reactions, &mut def.cursor.reaction);
        ui.add_space(SMALL_GAP);
        card(ui, |ui| {
            if def.cursor.reaction != Reaction::Ignore {
                row(ui, t!("Percebe a", "Notices at"), "", |ui| {
                    _ = number(ui, &mut def.cursor.radius, 0.0..=2000.0, 1.0, " px")
                });
            }
            toggle(ui, t!("Cumprimenta os outros", "Greets the others"), "", &mut def.social);
            // Só quem anda no chão pula nas janelas.
            if def.anchor == Anchor::Bottom {
                let mut climbs = def.climb.chance > 0.0;
                toggle(ui, t!("Sobe nas janelas", "Climbs on windows"), "", &mut climbs);
                if climbs != (def.climb.chance > 0.0) {
                    def.climb.chance = if climbs { Climb::default().chance } else { 0.0 };
                }
                if climbs {
                    percent(ui, t!("Chance a cada pausa", "Chance at each pause"), &mut def.climb.chance);
                    row(ui, t!("Pula até", "Jumps up to"), "", |ui| {
                        _ = number(ui, &mut def.climb.jump, 0.0..=3000.0, 2.0, " px")
                    });
                }
            }
        });
    }
}

/// Uma chance de 0 a 1, mostrada de 1% a 100%.
fn percent(ui: &mut Ui, title: &str, chance: &mut f32) {
    let mut value = (*chance * 100.0).round().max(1.0) as u32;
    row(ui, title, "", |ui| {
        if number(ui, &mut value, 1..=100, 0.2, "%") {
            *chance = value as f32 / 100.0;
        }
    });
}

/// A cor e o nome da animação, com a linha realçada se for a escolhida.
fn mark_row(ui: &Ui, rect: Rect, i: usize, on: bool, over: bool) {
    let whole = rect.expand2(vec2(13.0, -1.0));
    if on || over {
        ui.painter().rect_filled(whole, 0.0, if on { colors().accent_soft } else { colors().background });
    }
    ui.painter().rect_filled(
        Rect::from_center_size(rect.left_center() + vec2(6.0, 0.0), Vec2::splat(12.0)),
        3.0,
        COLORS[i],
    );
    let font = if on { semibold(14.0) } else { font(14.0) };
    ui.painter().text(rect.left_center() + vec2(22.0, 0.0), Align2::LEFT_CENTER, anim_name(i), font, colors().ink);
}

fn anim_row(ui: &mut Ui, draft: &mut Draft, selected: &mut usize, i: usize) {
    let rect = row_rect(ui, "", "");
    let response = hot(ui, rect.expand2(vec2(14.0, 0.0)), anim_name(i), true);
    mark_row(ui, rect, i, *selected == i, response.hovered());
    let detail = match (draft.anim(i), i) {
        (Some(a), _) if a.count == 1 => t!("1 quadro", "1 frame").to_owned(),
        (Some(a), _) => tf!("{} quadros", "{} frames", a.count),
        (None, 1) => t!("fica no 1º quadro de andar", "stays on the 1st walking frame").to_owned(),
        (None, 4) => t!("usa parado, mais devagar", "uses standing, slower").to_owned(),
        (None, _) => t!("usa andando", "uses walking").to_owned(),
    };
    // Andar é obrigatório: sem chave.
    let right = rect.right_center() - vec2(if i > 0 { 50.0 } else { 0.0 }, 0.0);
    ui.painter().text(right, Align2::RIGHT_CENTER, detail, font(13.0), colors().muted);
    if i > 0 {
        let place = Rect::from_center_size(rect.right_center() - vec2(19.0, 0.0), vec2(42.0, 30.0));
        let key = hot(ui, place, &format!("liga {i}"), true);
        if key.clicked() {
            draft.toggle_anim(i);
            *selected = i;
        }
        switch(ui, rect.right_center(), draft.anim(i).is_some(), &key);
    }
    if response.clicked() {
        *selected = i;
    }
}

/// O buddy indo e voltando na borda dele, como na tela a 100%.
fn walk(ui: &Ui, stage: Rect, sheet: &Sheet, draft: &Draft) {
    let (def, [w, h]) = (&draft.def, draft.frame());
    let size = vec2(w as f32, h as f32) * def.scale;
    let sideways = matches!(def.anchor, Anchor::Left | Anchor::Right);
    let length = if sideways { stage.height() } else { stage.width() };
    let room = (length - size.x).max(1.0);
    let time = ui.input(|i| i.time) as f32;
    let way = (time * def.speed) % (2.0 * room);
    let (along, forward) = if way < room { (way, true) } else { (2.0 * room - way, false) };
    let up = crate::decor::up(def.anchor);
    let up = vec2(up[0], up[1]);
    // A direita do desenho, depois de girado para os pés ficarem na borda.
    let right = vec2(-up.y, up.x);
    let positive_is_right = matches!(def.anchor, Anchor::Bottom | Anchor::Left);
    let looks_right = forward == positive_is_right;
    let side = if looks_right == (def.frames.facing == Facing::Right) { right } else { -right };
    let anim = def.frames.walk;
    let center = match def.anchor {
        Anchor::Bottom => pos2(stage.left() + along + size.x / 2.0, stage.bottom() - def.padding - size.y / 2.0),
        Anchor::Top => pos2(stage.left() + along + size.x / 2.0, stage.top() + def.padding + size.y / 2.0),
        Anchor::Left => pos2(stage.left() + def.padding + size.y / 2.0, stage.top() + along + size.x / 2.0),
        Anchor::Right => pos2(stage.right() - def.padding - size.y / 2.0, stage.top() + along + size.x / 2.0),
    };
    // Como no app: os pés vão para onde ficaria o meio da base do quadro.
    let center = anim
        .feet
        .or(def.feet)
        .map_or(center, |feet| center + (side * (w as f32 / 2.0 - feet.x) - up * (h as f32 - feet.y)) * def.scale);
    let uv = sheet.uv(draft, [anim.start + canvas::playing(ui, anim), anim.row]);
    let mut mesh = Mesh::with_texture(sheet.texture.id());
    for (x, y, corner) in [
        (-0.5, 0.5, uv.left_top()),
        (0.5, 0.5, uv.right_top()),
        (0.5, -0.5, uv.right_bottom()),
        (-0.5, -0.5, uv.left_bottom()),
    ] {
        let pos = center + side * (x * size.x) + up * (y * size.y);
        mesh.vertices.push(egui::epaint::Vertex { pos, uv: corner, color: egui::Color32::WHITE });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    ui.painter().with_clip_rect(stage).add(Shape::mesh(mesh));
    if def.speed > 0.0 {
        ui.ctx().request_repaint_after_secs(1.0 / 30.0);
    }
}
