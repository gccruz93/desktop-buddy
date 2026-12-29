//! A aparência das nossas janelas: cores, textos e controles, para as
//! configurações ([`crate::settings`]) e o editor ([`crate::editor`]).

use std::ops::RangeInclusive;

use egui::emath::Numeric;
use egui::{
    Align, Align2, Color32, ColorImage, CursorIcon, DragValue, EventFilter, FontFamily, FontId, Key, Layout, Pos2,
    Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, pos2, vec2,
};

use image::RgbaImage;

use crate::config::BuddyKind;
pub use crate::theme::{colors, images, round, theme};

/// Espaço entre blocos.
pub const GAP: f32 = 16.0;
/// Espaço entre coisas do mesmo bloco.
pub const SMALL_GAP: f32 = 8.0;

/// Nome da fonte mais grossa entre as da janela.
pub const SEMIBOLD: &str = "semibold";

/// Um tipo de buddy: nome e um quadro do desenho dele.
pub struct Kind {
    pub name: String,
    pub texture: TextureHandle,
    /// O quadro dentro da textura, e o tamanho dele em pixels.
    pub uv: Rect,
    pub size: Vec2,
    /// O que a coleção diz dele.
    pub info: Vec<(String, String)>,
}

/// Imagem para o egui, só com o pedaço `[x, y, largura, altura]`.
pub fn piece(sheet: &RgbaImage, [x, y, w, h]: [u32; 4]) -> ColorImage {
    let part = image::imageops::crop_imm(sheet, x, y, w, h).to_image();
    ColorImage::from_rgba_unmultiplied([w as usize, h as usize], part.as_raw())
}

/// Os tipos de buddy com o primeiro quadro de cada um.
pub fn load_kinds(ctx: &egui::Context, kinds: &[BuddyKind]) -> Vec<Kind> {
    let load = |k: &BuddyKind| {
        let f = &k.def.frames;
        let still = f.idle.unwrap_or(f.walk);
        let image = piece(&k.sheet, [still.start * f.width, still.row * f.height, f.width, f.height]);
        Kind {
            name: k.def.label().to_owned(),
            texture: ctx.load_texture(&k.def.name, image, TextureOptions::NEAREST),
            uv: Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            size: vec2(f.width as f32, f.height as f32),
            info: k.def.facts().to_vec(),
        }
    };
    kinds.iter().map(load).collect()
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), radius + 2.0, Stroke::new(2.0, colors().ink), StrokeKind::Outside);
    }
}

/// Área clicável; desativada, não reage nem recebe o foco do teclado.
pub fn hot(ui: &Ui, rect: Rect, name: &str, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, ui.scope_id().with(name), sense);
    if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}

pub fn faded(color: Color32, enabled: bool) -> Color32 {
    if enabled { color } else { color.gamma_multiply(0.4) }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    /// Ligado agora (ex.: pausado).
    Active,
    Main,
}

pub fn button_in(ui: &Ui, rect: Rect, text: &str, look: Look, enabled: bool) -> bool {
    let response = hot(ui, rect, text, enabled);
    let over = response.hovered() && enabled;
    if let Some(images) = images(ui) {
        let down = over && response.is_pointer_button_down_on();
        let image = match look {
            _ if !enabled => &images.button_off,
            Look::Active => &images.button_on,
            _ if down => &images.button_on,
            Look::Main => &images.button_over,
            Look::Plain => {
                if over {
                    &images.button_over
                } else {
                    &images.button
                }
            }
        };
        image.fill(ui, rect);
        let ink = faded(colors().ink, enabled);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, semibold(14.0), ink);
        focus_ring(ui, &response, rect, round(7.0));
        return response.clicked();
    }
    let (fill, ink) = match look {
        Look::Plain => (if over { colors().button_hover } else { colors().button }, colors().ink),
        Look::Active => (colors().accent_soft, colors().ink),
        Look::Main => (if over { colors().accent_dark } else { colors().accent }, colors().on_accent),
    };
    ui.painter().rect_filled(rect, round(7.0), fill);
    if look == Look::Active {
        ui.painter().rect_stroke(rect, round(7.0), Stroke::new(1.0, colors().accent), StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, semibold(14.0), faded(ink, enabled));
    focus_ring(ui, &response, rect, round(7.0));
    response.clicked()
}

/// Botões do mesmo tamanho lado a lado. Devolve qual foi clicado.
pub fn buttons(ui: &mut Ui, items: &[(&str, Look, bool)]) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let mut clicked = None;
    for (i, &(text, look, enabled)) in items.iter().enumerate() {
        if button_in(ui, cell(rect, i, items.len()), text, look, enabled) {
            clicked = Some(i);
        }
    }
    clicked
}

/// A coluna `i` de `n` iguais dentro de `rect`.
pub fn cell(rect: Rect, i: usize, n: usize) -> Rect {
    let width = (rect.width() - SMALL_GAP * (n - 1) as f32) / n as f32;
    Rect::from_min_size(pos2(rect.left() + i as f32 * (width + SMALL_GAP), rect.top()), vec2(width, rect.height()))
}

pub fn heading(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, text, semibold(13.0), colors().ink);
    ui.add_space(SMALL_GAP);
}

/// Quadro branco em volta das linhas.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let background = ui.painter().add(egui::Shape::Noop);
    let rect = ui.scope(add).response.rect;
    if let Some(images) = images(ui) {
        return ui.painter().set(background, images.panel.filling(rect));
    }
    let stroke = Stroke::new(1.0, colors().line);
    ui.painter()
        .set(background, egui::epaint::RectShape::new(rect, round(8.0), colors().card, stroke, StrokeKind::Inside));
}

/// Linha de um quadro: título, explicação e o espaço à direita.
pub fn row_rect(ui: &mut Ui, title: &str, detail: &str) -> Rect {
    let height = if detail.is_empty() { 46.0 } else { 54.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if rect.top() > ui.min_rect().top() + 1.0 {
        ui.painter().hline(rect.x_range().shrink(1.0), rect.top(), Stroke::new(1.0, colors().line));
    }
    let inner = rect.shrink2(vec2(14.0, 0.0));
    if detail.is_empty() {
        ui.painter().text(inner.left_center(), Align2::LEFT_CENTER, title, font(14.0), colors().ink);
    } else {
        let middle = inner.left_center();
        ui.painter().text(middle - vec2(0.0, 9.0), Align2::LEFT_CENTER, title, font(14.0), colors().ink);
        ui.painter().text(middle + vec2(0.0, 9.0), Align2::LEFT_CENTER, detail, font(12.0), colors().muted);
    }
    inner
}

pub fn row(ui: &mut Ui, title: &str, detail: &str, control: impl FnOnce(&mut Ui)) {
    let rect = row_rect(ui, title, detail);
    let layout = Layout::right_to_left(Align::Center);
    let mut right = ui.new_child(UiBuilder::new().id_salt(title).max_rect(rect).layout(layout));
    right.spacing_mut().item_spacing.x = SMALL_GAP;
    control(&mut right);
}

/// O espaço que um [`switch`] ocupa numa linha com outras coisas.
pub fn switch_size(ui: &Ui) -> Vec2 {
    images(ui).map_or(vec2(40.0, 24.0), |images| images.check.size())
}

pub fn switch(ui: &Ui, right: Pos2, on: bool, response: &Response) {
    if let Some(images) = images(ui) {
        let image = if on { &images.check_on } else { &images.check };
        let size = image.size();
        let rect = Rect::from_min_size(right - vec2(size.x, size.y / 2.0), size);
        image.center(ui, rect);
        return focus_ring(ui, response, rect, round(4.0));
    }
    let rect = Rect::from_min_size(right - vec2(38.0, 10.0), vec2(38.0, 20.0));
    let t = ui.ctx().animate_bool_responsive(response.id, on);
    let fill = colors().card.lerp_to_gamma(colors().accent, t);
    let edge = colors().switch_off.lerp_to_gamma(colors().accent, t);
    ui.painter().rect(rect, 10.0, fill, Stroke::new(1.5, edge), StrokeKind::Inside);
    let knob = pos2(egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t), rect.center().y);
    ui.painter().circle_filled(knob, 6.0, colors().switch_off.lerp_to_gamma(Color32::WHITE, t));
    focus_ring(ui, response, rect, 10.0);
}

/// Linha que liga e desliga clicando em qualquer lugar dela.
pub fn toggle(ui: &mut Ui, title: &str, detail: &str, on: &mut bool) {
    let rect = row_rect(ui, title, detail);
    let response = hot(ui, rect, title, true);
    if response.clicked() {
        *on = !*on;
    }
    switch(ui, rect.right_center(), *on, &response);
}

/// `−` valor `+`. Devolve `Some(true)` para mais e `Some(false)` para menos.
pub fn stepper(ui: &mut Ui, name: &str, text: &str, less: bool, more: bool) -> Option<bool> {
    const SIDE: f32 = 30.0;
    let ink = faded(colors().ink, less || more);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), semibold(14.0), ink);
    let size = vec2(galley.size().x.max(24.0).ceil() + 2.0 * SIDE, SIDE);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let images = images(ui);
    match &images {
        Some(images) => images.field.fill(ui, rect),
        None => _ = ui.painter().rect_filled(rect, round(6.0), colors().button),
    }
    let mut pressed = None;
    let sides = [(rect.left(), false, less), (rect.right() - SIDE, true, more)];
    for (left, plus, enabled) in sides {
        let side = Rect::from_min_size(pos2(left, rect.top()), Vec2::splat(SIDE));
        let response = hot(ui, side, &format!("{name}{plus}"), enabled);
        let over = response.hovered() && enabled;
        if let Some(images) = &images {
            let image = if plus { &images.more } else { &images.less };
            // Aperta com o clique, como os botões.
            let down = if over && response.is_pointer_button_down_on() { 1.0 } else { 0.0 };
            image.tinted(ui, side.translate(vec2(0.0, down)), faded(Color32::WHITE, enabled));
        } else {
            if over {
                ui.painter().rect_filled(side, round(6.0), colors().button_hover);
            }
            let (c, stroke) = (side.center(), Stroke::new(1.3, faded(colors().muted, enabled)));
            ui.painter().hline(c.x - 4.5..=c.x + 4.5, c.y, stroke);
            if plus {
                ui.painter().vline(c.x, c.y - 4.5..=c.y + 4.5, stroke);
            }
        }
        focus_ring(ui, &response, side, round(6.0));
        if response.clicked() {
            pressed = Some(plus);
        }
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    pressed
}

/// Controle deslizante de passos inteiros, com o valor escrito ao lado. Também
/// anda com as setas do teclado.
pub fn slider(ui: &mut Ui, name: &str, text: &str, position: &mut usize, range: std::ops::RangeInclusive<usize>) {
    let (label, _) = ui.allocate_exact_size(vec2(52.0, 20.0), Sense::hover());
    ui.painter().text(label.right_center(), Align2::RIGHT_CENTER, text, font(14.0), colors().muted);

    let (first, last) = (*range.start(), *range.end());
    // Menor ao lado do liga e desliga do app, que pode ser largo.
    let width = (180.0 - switch_size(ui).x).min(140.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click_and_drag());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let images = images(ui);
    // O botão não passa das pontas.
    let reach = images.as_ref().map_or(8.0, |images| images.knob.size().x / 2.0);
    let track = rect.shrink2(vec2(reach, 0.0));
    if let Some(p) = response.interact_pointer_pos() {
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *position = first + (t * (last - first) as f32).round() as usize;
    }
    if response.has_focus() {
        let filter = EventFilter { horizontal_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
        let (left, right) = ui.input(|i| (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        *position = (*position + usize::from(right)).saturating_sub(usize::from(left)).clamp(first, last);
    }

    let t = (*position - first) as f32 / (last - first) as f32;
    let knob = pos2(egui::lerp(track.x_range().min..=track.x_range().max, t), track.center().y);
    if let Some(images) = &images {
        images.rail.fill(ui, Rect::from_center_size(rect.center(), vec2(rect.width(), images.rail.size().y)));
        let place = Rect::from_center_size(knob, images.knob.size());
        images.knob.center(ui, place);
        return focus_ring(ui, &response, place, 2.0);
    }
    let line = Rect::from_center_size(track.center(), vec2(track.width(), 4.0));
    ui.painter().rect_filled(line, 2.0, colors().track);
    ui.painter().rect_filled(line.with_max_x(knob.x), 2.0, colors().accent);
    ui.painter().circle(knob, 8.0, colors().card, Stroke::new(1.0, colors().switch_off));
    ui.painter().circle_filled(knob, 5.0, colors().accent);
    focus_ring(ui, &response, Rect::from_center_size(knob, Vec2::splat(16.0)), 8.0);
}

/// O desenho do buddy no meio de `area`, ampliado sem borrar: cada pixel dele
/// vira um número inteiro de pixels da tela.
pub fn sprite(ui: &Ui, kind: &Kind, area: Rect) {
    tinted(ui, kind, area, Color32::WHITE);
}

fn tinted(ui: &Ui, kind: &Kind, area: Rect, tint: Color32) {
    let zoom = ui.ctx().pixels_per_point();
    let fit = (area.width() / kind.size.x).min(area.height() / kind.size.y);
    let whole = (fit * zoom).floor() / zoom;
    let size = kind.size * if whole > 0.0 { whole } else { fit };
    let corner = (area.center() - size / 2.0) * zoom;
    let corner = pos2(corner.x.round(), corner.y.round()) / zoom;
    ui.painter().image(kind.texture.id(), Rect::from_min_size(corner, size), kind.uv, tint);
}

/// O campo de busca da lista.
pub fn search_box(ui: &mut Ui, text: &mut String) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    if let Some(images) = images(ui) {
        images.field.fill(ui, rect);
    } else {
        ui.painter().rect(rect, round(6.0), colors().card, Stroke::new(1.0, colors().line), StrokeKind::Inside);
    }
    let field = egui::TextEdit::singleline(text)
        .id_salt("busca")
        .frame(egui::Frame::NONE)
        .font(font(14.0))
        .text_color(colors().ink)
        .hint_text(
            egui::RichText::new(t!("Procurar pelo nome", "Search by name")).font(font(14.0)).color(colors().muted),
        )
        .char_limit(40)
        .align(Align2::LEFT_CENTER);
    ui.put(rect.shrink2(vec2(10.0, 2.0)), field);
}

/// Um tipo de buddy para escolher; sem ser `known`, só uma silhueta.
pub fn tile(ui: &Ui, rect: Rect, kind: &Kind, index: usize, enabled: bool, known: bool) -> bool {
    let response = hot(ui, rect, &format!("tipo {index}"), enabled);
    let over = response.hovered() && enabled;
    let picture = Rect::from_min_size(pos2(rect.center().x - 32.0, rect.top() + 6.0), Vec2::splat(64.0));
    if let Some(images) = images(ui) {
        if over { &images.panel_over } else { &images.panel }.fill(ui, rect);
        images.slot.center(ui, picture);
    } else {
        let (fill, edge) = if over { (colors().accent_soft, colors().accent) } else { (colors().card, colors().line) };
        ui.painter().rect(rect, round(8.0), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    let tint = if known { faded(Color32::WHITE, enabled) } else { Color32::from_black_alpha(200) };
    tinted(ui, kind, picture, tint);
    let name = if known { kind.name.clone() } else { "???".into() };
    let mut job = egui::text::LayoutJob::simple_singleline(name, font(14.0), faded(colors().ink, enabled));
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 12.0);
    let galley = ui.painter().layout_job(job);
    let at = pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 7.0 - galley.size().y);
    ui.painter().galley(at, galley, colors().ink);
    focus_ring(ui, &response, rect, round(8.0));
    response.clicked()
}

/// Altura de cada opção de um [`menu`], e a folga em volta da lista.
const OPTION: f32 = 27.0;
const MENU_EDGE: f32 = 4.0;

/// Altura de um [`menu`] com `rows` opções à vista.
pub fn menu_height(rows: usize) -> f32 {
    rows as f32 * OPTION + 2.0 * MENU_EDGE
}

/// Uma opção por linha, como numa conversa de NPC: até `rows` à vista, e o
/// resto rolando. `find` = rola até a escolhida. Devolve a posição da clicada.
pub fn menu(ui: &mut Ui, name: &str, options: &[&str], on: usize, rows: usize, find: bool) -> Option<usize> {
    let shown = options.len().min(rows);
    let (frame, _) = ui.allocate_exact_size(vec2(ui.available_width(), menu_height(shown)), Sense::hover());
    if let Some(images) = images(ui) {
        images.panel.fill(ui, frame);
    } else {
        ui.painter().rect(frame, round(8.0), colors().card, Stroke::new(1.0, colors().line), StrokeKind::Inside);
    }
    let mut area = egui::ScrollArea::vertical().id_salt(name).auto_shrink(false);
    if find {
        // Com a escolhida no meio, se der.
        area = area.vertical_scroll_offset(on.saturating_sub(shown / 2).min(options.len() - shown) as f32 * OPTION);
    }
    let mut clicked = None;
    let mut inner = ui.new_child(UiBuilder::new().id_salt(name).max_rect(frame.shrink(MENU_EDGE)));
    area.show(&mut inner, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (i, text) in options.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), OPTION), Sense::hover());
            let response = hot(ui, rect, &format!("opção {i}"), true);
            if i == on {
                ui.painter().rect_filled(rect, round(4.0), colors().accent_soft);
            } else if response.hovered() {
                ui.painter().rect_filled(rect, round(4.0), colors().button);
            }
            let font = if i == on { semibold(14.0) } else { font(14.0) };
            let left = rect.left_center() + vec2(10.0, 0.0);
            ui.painter().text(left, Align2::LEFT_CENTER, text, font, colors().ink);
            focus_ring(ui, &response, rect.shrink(2.0), round(4.0));
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// Escolha entre poucas opções, lado a lado. `true` se mudou.
pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, options: &[(&str, T)], value: &mut T) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let images = images(ui);
    if images.is_none() {
        ui.painter().rect_filled(rect, round(7.0), colors().button);
    }
    let width = rect.width() / options.len() as f32;
    let old = *value;
    for (i, &(text, option)) in options.iter().enumerate() {
        let left = rect.left() + i as f32 * width;
        let place = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
        let response = hot(ui, place, text, true);
        let on = old == option;
        if let Some(images) = &images {
            if on || response.hovered() { &images.button_over } else { &images.button }.fill(ui, place);
        } else if on {
            ui.painter().rect(
                place,
                round(7.0),
                colors().accent_soft,
                Stroke::new(1.0, colors().accent),
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(place, round(7.0), colors().button_hover);
        }
        let font = if on { semibold(13.0) } else { font(13.0) };
        ui.painter().text(place.center(), Align2::CENTER_CENTER, text, font, colors().ink);
        focus_ring(ui, &response, place, round(7.0));
        if response.clicked() {
            *value = option;
        }
    }
    *value != old
}

/// Número que se digita ou se arrasta. `true` se mudou.
pub fn number<N: Numeric>(ui: &mut Ui, value: &mut N, range: RangeInclusive<N>, speed: f64, unit: &str) -> bool {
    let visuals = ui.visuals_mut();
    for (state, fill) in [
        (&mut visuals.widgets.inactive, colors().button),
        (&mut visuals.widgets.hovered, colors().button_hover),
        (&mut visuals.widgets.active, colors().button_hover),
    ] {
        (state.weak_bg_fill, state.fg_stroke.color) = (fill, colors().ink);
        state.corner_radius = round(6.0).into();
    }
    let field = DragValue::new(value)
        .range(range)
        .speed(speed)
        .suffix(unit.to_owned())
        // Aqui se escreve com vírgula, e os inteiros sem casas.
        .custom_formatter(|value, _| ((value * 100.0).round() / 100.0).to_string().replace('.', ","))
        .custom_parser(|text| text.trim().replace(',', ".").parse().ok())
        .min_size(vec2(64.0, 28.0));
    ui.add(field).changed()
}

/// Com as imagens do app, a barra de rolagem fica sempre à vista e tem lugar
/// próprio, em vez de passar por cima do conteúdo.
pub fn scroll_look(ui: &mut Ui) {
    if theme().skin.is_none() {
        return;
    }
    let style = ui.style_mut();
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 14.0,
        bar_inner_margin: 6.0,
        foreground_color: false,
        ..egui::style::ScrollStyle::solid()
    };
    let visuals = &mut style.visuals;
    visuals.extreme_bg_color = colors().button;
    let widgets = &mut visuals.widgets;
    for (state, fill) in [
        (&mut widgets.inactive, colors().accent),
        (&mut widgets.hovered, colors().accent),
        (&mut widgets.active, colors().accent),
    ] {
        state.bg_fill = fill;
        state.corner_radius = 2.0.into();
    }
}

/// Barra de título: o desenho, o nome e o X. Devolve se ela está sendo
/// arrastada e se é para fechar.
pub fn title_bar(ui: &mut Ui, rect: Rect, kind: Option<&Kind>, name: &str) -> (bool, bool) {
    let images = images(ui);
    if let Some(images) = &images {
        images.title.fill(ui, rect);
    }
    let (handle, close) = rect.split_left_right_at_x(rect.right() - 46.0);
    let drag = ui.interact(handle, ui.scope_id().with("mover"), Sense::drag()).is_pointer_button_down_on();
    if let Some(kind) = kind {
        sprite(ui, kind, Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - 16.0), Vec2::splat(32.0)));
    }
    let left = pos2(rect.left() + 48.0, rect.center().y);
    ui.painter().text(left, Align2::LEFT_CENTER, name, semibold(14.0), colors().ink);

    let response = hot(ui, close, "fechar", true);
    if let Some(images) = &images {
        if response.hovered() { &images.close_over } else { &images.close }.center(ui, close);
        focus_ring(ui, &response, close.shrink(6.0), round(4.0));
        return (drag, response.clicked());
    }
    if response.hovered() {
        ui.painter().rect_filled(close, 0.0, colors().button_hover);
    }
    let (c, stroke) = (close.center(), Stroke::new(1.2, colors().ink));
    for side in [-4.5, 4.5] {
        ui.painter().line_segment([c + vec2(-4.5, -side), c + vec2(4.5, side)], stroke);
    }
    focus_ring(ui, &response, close.shrink(6.0), 4.0);
    (drag, response.clicked())
}

/// Contorno tracejado: aqui se solta um arquivo.
pub fn dashed(ui: &Ui, rect: Rect, color: egui::Color32) {
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
    ui.painter().extend(Shape::dashed_line(&corners, Stroke::new(1.5, color), 8.0, 6.0));
}

/// Cobre `area` enquanto um arquivo está sendo arrastado sobre a janela.
pub fn drop_hint(ui: &Ui, area: Rect, text: &str) {
    ui.painter().rect_filled(area, 0.0, colors().accent_soft.gamma_multiply(0.94));
    dashed(ui, area.shrink(12.0), colors().accent);
    ui.painter().text(area.center(), Align2::CENTER_CENTER, text, semibold(20.0), colors().accent_dark);
}
