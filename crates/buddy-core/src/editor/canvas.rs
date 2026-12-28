//! As áreas do editor em que se mexe com o mouse em cima do desenho: marcar
//! quadros, a pílula da área clicável, os pés e a cabeça.

use egui::{
    Color32, CursorIcon, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2,
};

use super::draft::{ANIMS, Draft, anim_name};
use crate::config::{Animation, Feet, Head, Hitbox};
use crate::widgets::*;

/// A cor de cada animação, na ordem de [`ANIMS`].
pub const COLORS: [Color32; 5] = [
    Color32::from_rgb(0x2f, 0x8f, 0x4e),
    Color32::from_rgb(0x2b, 0x6c, 0xc4),
    Color32::from_rgb(0xd9, 0x7a, 0x0b),
    Color32::from_rgb(0xb8, 0x3a, 0x8a),
    Color32::from_rgb(0x6a, 0x4f, 0xc2),
];
const PILL: Color32 = Color32::from_rgb(0xe0, 0xa8, 0x00);
/// Lado dos quadradinhos do fundo xadrez, em pontos.
const CHECK: f32 = 10.0;
/// Lado da área em que um ponto da pílula pode ser pego.
const HANDLE: f32 = 18.0;

/// O sheet na GPU e o fundo que mostra o que é transparente.
pub struct Sheet {
    pub texture: TextureHandle,
    pub checker: TextureHandle,
}

impl Sheet {
    pub fn background(&self, ui: &Ui, rect: Rect, radius: f32) {
        let uv = Rect::from_min_size(Pos2::ZERO, rect.size() / (2.0 * CHECK));
        let shape = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE);
        ui.painter().add(shape.with_texture(self.checker.id(), uv));
    }

    /// Onde a célula `[coluna, linha]` está na textura.
    pub fn uv(&self, draft: &Draft, [col, row]: [u32; 2]) -> Rect {
        let [w, h] = draft.frame().map(|v| v as f32);
        let sheet = vec2(draft.sheet.width() as f32, draft.sheet.height() as f32);
        // Recuo mínimo para não pegar a borda do quadro vizinho.
        let area = Rect::from_min_size(pos2(col as f32 * w, row as f32 * h), vec2(w, h)).shrink(0.01);
        Rect::from_min_max((area.min.to_vec2() / sheet).to_pos2(), (area.max.to_vec2() / sheet).to_pos2())
    }

    pub fn frame(&self, ui: &Ui, draft: &Draft, cell: [u32; 2], rect: Rect) {
        let [cols, rows] = draft.grid();
        // Enquanto se acerta o tamanho, o quadro pode nem existir.
        if cell[0] < cols && cell[1] < rows {
            ui.painter().image(self.texture.id(), rect, self.uv(draft, cell), Color32::WHITE);
        }
    }
}

/// Quantos pontos vale um pixel do desenho para `size` caber em `room`. Ao
/// ampliar, cada pixel dele vira um número inteiro de pixels da tela.
pub fn fit(ui: &Ui, size: Vec2, room: Vec2) -> f32 {
    let zoom = ui.ctx().pixels_per_point();
    let fit = (room.x / size.x).min(room.y / size.y);
    let whole = (fit * zoom).floor() / zoom;
    if whole > 0.0 { whole } else { fit }
}

/// O retângulo de um quadro no meio de `area`.
pub fn centered(ui: &Ui, draft: &Draft, area: Rect) -> Rect {
    let [w, h] = draft.frame().map(|v| v as f32);
    let size = vec2(w, h) * fit(ui, vec2(w, h), area.size());
    let zoom = ui.ctx().pixels_per_point();
    let corner = (area.center() - size / 2.0) * zoom;
    Rect::from_min_size(pos2(corner.x.round(), corner.y.round()) / zoom, size)
}

/// O quadro de agora de uma animação rodando, e pede o próximo.
pub fn playing(ui: &Ui, anim: Animation) -> u32 {
    if anim.count <= 1 || anim.fps <= 0.0 {
        return 0;
    }
    let position = ui.input(|i| i.time) * f64::from(anim.fps);
    ui.ctx().request_repaint_after_secs(((1.0 - position.fract()) as f32 / anim.fps).max(0.005));
    (position as u64 % u64::from(anim.count)) as u32
}

// ---- o sheet ----

/// O sheet inteiro com a grade e as animações. Arrastar marca os quadros da
/// animação `selected`; clicar numa já marcada a escolhe.
pub fn sheet(ui: &mut Ui, area: Rect, sheet: &Sheet, draft: &mut Draft, selected: &mut usize, zoom: f32) {
    let image = vec2(draft.sheet.width() as f32, draft.sheet.height() as f32) * zoom;
    let mut inside = ui.new_child(egui::UiBuilder::new().id_salt("sheet").max_rect(area));
    ScrollArea::both().auto_shrink(false).show(&mut inside, |ui| {
        let (room, _) = ui.allocate_exact_size(image.max(ui.available_size()), Sense::hover());
        let rect = Rect::from_center_size(room.center(), image);
        let rect = rect.translate(rect.min.round() - rect.min);
        let response = ui.interact(rect, ui.scope_id().with("quadros"), Sense::click_and_drag());
        let response = response.on_hover_cursor(CursorIcon::Crosshair);
        sheet.background(ui, rect, 0.0);
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        ui.painter().image(sheet.texture.id(), rect, whole, Color32::WHITE);

        let ([w, h], [cols, rows]) = (draft.frame(), draft.grid());
        let side = vec2(w as f32, h as f32) * zoom;
        let cells = |col: u32, row: u32, count: u32| {
            let corner = rect.min + vec2(col as f32 * side.x, row as f32 * side.y);
            Rect::from_min_size(corner, vec2(count as f32 * side.x, side.y))
        };
        // Quadros minúsculos (digitando o tamanho): a grade só taparia tudo.
        if side.x >= 4.0 && side.y >= 4.0 {
            let grid = cells(0, 0, cols).union(cells(0, rows.saturating_sub(1), cols));
            let stroke = Stroke::new(1.0, colors().switch_off.gamma_multiply(0.55));
            for col in 0..=cols {
                ui.painter().vline(grid.left() + col as f32 * side.x, grid.y_range(), stroke);
            }
            for row in 0..=rows {
                ui.painter().hline(grid.x_range(), grid.top() + row as f32 * side.y, stroke);
            }
        }

        let cell_at = |p: Pos2| {
            let p = p - rect.min;
            let at = |v: f32, side: f32, count: u32| ((v / side).max(0.0) as u32).min(count.saturating_sub(1));
            [at(p.x, side.x, cols), at(p.y, side.y, rows)]
        };
        let hovered = response.hover_pos().map(cell_at);
        if let (Some(p), true) = (response.interact_pointer_pos(), response.dragged()) {
            let from = cell_at(ui.input(|i| i.pointer.press_origin()).unwrap_or(p));
            draft.mark(*selected, from, cell_at(p)[0]);
        } else if let (true, Some(cell)) = (response.clicked(), hovered) {
            match draft.anim_at(cell, *selected) {
                Some(i) => *selected = i,
                None => draft.mark(*selected, cell, cell[0]),
            }
        } else if let Some([col, row]) = hovered {
            ui.painter().rect_filled(cells(col, row, 1), 0.0, COLORS[*selected].gamma_multiply(0.15));
        }

        // A escolhida por último, por cima das outras.
        for i in (0..ANIMS.len()).filter(|i| i != selected).chain([*selected]) {
            let Some(a) = draft.anim(i) else { continue };
            // Longe da imagem não há o que mostrar; o rodapé avisa.
            if a.row >= rows || a.start >= cols {
                continue;
            }
            let (place, on) = (cells(a.start, a.row, a.count.min(cols - a.start)), i == *selected);
            if on {
                ui.painter().rect_filled(place, 3.0, COLORS[i].gamma_multiply(0.16));
            }
            let stroke = Stroke::new(if on { 3.0 } else { 1.5 }, COLORS[i]);
            ui.painter().rect_stroke(place, 3.0, stroke, StrokeKind::Inside);
            let galley = ui.painter().layout_no_wrap(anim_name(i).to_owned(), semibold(11.0), Color32::WHITE);
            let tag = Rect::from_min_size(place.min, galley.size() + vec2(10.0, 3.0));
            if tag.width() <= place.width() && tag.height() <= place.height() / 2.0 {
                ui.painter().rect_filled(tag, 3.0, COLORS[i]);
                ui.painter().galley(tag.min + vec2(5.0, 1.5), galley, Color32::WHITE);
            }
        }
    });
}

// ---- a pílula ----

/// Um arrasto da pílula: como ela estava e onde o mouse a pegou.
#[derive(Debug, Clone, Copy)]
pub struct Grab {
    start: Hitbox,
    from: Pos2,
}

/// Muda a pílula pelo ponto `[x, y]` (-1, 0 ou 1 em cada direção; `[0, 0]` =
/// ela toda), `delta` em pixels do quadro.
fn moved(h: Hitbox, [x, y]: [i32; 2], delta: Vec2) -> Hitbox {
    let delta = delta.round();
    if [x, y] == [0, 0] {
        return Hitbox { x: h.x + delta.x, y: h.y + delta.y, ..h };
    }
    // O lado oposto fica parado, e ela nunca some.
    let side = |start: f32, len: f32, which: i32, delta: f32| match which {
        -1 => (start + delta.min(len - 1.0), len - delta.min(len - 1.0)),
        1 => (start, (len + delta).max(1.0)),
        _ => (start, len),
    };
    let ((x, width), (y, height)) = (side(h.x, h.width, x, delta.x), side(h.y, h.height, y, delta.y));
    Hitbox { x, y, width, height }
}

/// Se ela ainda toca o quadro (fora dele, o app não a aceita).
fn touches(h: Hitbox, [w, h_frame]: [u32; 2]) -> bool {
    h.x < w as f32 && h.y < h_frame as f32 && h.x + h.width > 0.0 && h.y + h.height > 0.0
}

/// A pílula sobre o quadro desenhado em `frame`, com pontos para mudá-la.
pub fn hitbox(ui: &mut Ui, area: Rect, frame: Rect, draft: &mut Draft, grab: &mut Option<Grab>) {
    let Some(h) = draft.def.hitbox else { return };
    let zoom = frame.width() / draft.frame()[0] as f32;
    let on_screen = |h: Hitbox| Rect::from_min_size(frame.min + vec2(h.x, h.y) * zoom, vec2(h.width, h.height) * zoom);
    let rect = on_screen(h);
    // O corpo primeiro: os pontos ficam por cima dele.
    let mut spots = vec![([0, 0], rect, CursorIcon::Grab)];
    for (x, y) in (-1..=1).flat_map(|y| (-1..=1).map(move |x| (x, y))).filter(|&p| p != (0, 0)) {
        let center = rect.center() + vec2(x as f32 * rect.width(), y as f32 * rect.height()) / 2.0;
        let cursor = match (x, y) {
            (0, _) => CursorIcon::ResizeVertical,
            (_, 0) => CursorIcon::ResizeHorizontal,
            _ if x == y => CursorIcon::ResizeNwSe,
            _ => CursorIcon::ResizeNeSw,
        };
        spots.push(([x, y], Rect::from_center_size(center, Vec2::splat(HANDLE)), cursor));
    }
    let mut now = h;
    for &(spot, place, cursor) in &spots {
        let response =
            ui.interact(place.intersect(area), ui.scope_id().with(spot), Sense::drag()).on_hover_cursor(cursor);
        let pointer = response.interact_pointer_pos();
        if let (true, Some(p)) = (response.drag_started(), pointer) {
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            *grab = Some(Grab { start: h, from });
        }
        if let (true, Some(p), Some(g)) = (response.dragged(), pointer, *grab) {
            let next = moved(g.start, spot, (p - g.from) / zoom);
            if touches(next, draft.frame()) {
                now = next;
            }
        }
        if response.drag_stopped() {
            *grab = None;
        }
    }
    if now != h {
        draft.def.hitbox = Some(now);
    }

    let painter = ui.painter().with_clip_rect(area);
    let rect = on_screen(now);
    let radius = rect.width().min(rect.height()) / 2.0;
    painter.rect(rect, radius, PILL.gamma_multiply(0.3), Stroke::new(2.5, PILL), StrokeKind::Inside);
    for ([x, y], ..) in spots.into_iter().skip(1) {
        let center = rect.center() + vec2(x as f32 * rect.width(), y as f32 * rect.height()) / 2.0;
        painter.rect(
            Rect::from_center_size(center, Vec2::splat(9.0)),
            2.0,
            colors().card,
            Stroke::new(1.5, colors().ink),
            StrokeKind::Inside,
        );
    }
}

// ---- os pés e a cabeça ----

/// Um ponto sobre o quadro, em pixels dele; arrastado, devolve onde ficou.
fn spot(
    ui: &mut Ui,
    frame: Rect,
    zoom: f32,
    name: &str,
    at: [f32; 2],
    color: Color32,
    fixed: bool,
) -> Option<[f32; 2]> {
    let mut at = at;
    let mut dragged = None;
    if !fixed {
        let grip = Rect::from_center_size(frame.min + vec2(at[0], at[1]) * zoom, Vec2::splat(HANDLE + 4.0));
        let response = ui.interact(grip, ui.scope_id().with(name), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
        if let (true, Some(p)) = (response.dragged(), response.interact_pointer_pos()) {
            let p = ((p - frame.min) / zoom).round();
            at = [p.x.clamp(0.0, frame.width() / zoom), p.y.clamp(0.0, frame.height() / zoom)];
            dragged = Some(at);
        }
    }
    let center = frame.min + vec2(at[0], at[1]) * zoom;
    let color = if fixed { colors().switch_off } else { color };
    ui.painter().hline(frame.x_range(), center.y, Stroke::new(1.0, color));
    ui.painter().circle(center, 6.0, color, Stroke::new(2.0, colors().card));
    ui.painter().text(center + vec2(10.0, -2.0), egui::Align2::LEFT_BOTTOM, name, semibold(12.0), color);
    dragged
}

/// Os pés e a cabeça sobre o quadro `cell`. Dá para arrastar os que não estão
/// no automático; a cabeça de altura automática só vai para os lados.
pub fn points(ui: &mut Ui, frame: Rect, cell: [u32; 2], draft: &mut Draft) {
    let [w, h] = draft.frame().map(|v| v as f32);
    let zoom = frame.width() / w;
    let feet = draft.def.feet.map_or([w / 2.0, h], |p| [p.x, p.y]);
    if let Some([x, y]) = spot(ui, frame, zoom, t!("Pés", "Feet"), feet, COLORS[0], draft.def.feet.is_none()) {
        draft.def.feet = Some(Feet { x, y });
    }
    let head = draft.head(cell);
    if let Some([x, y]) = spot(ui, frame, zoom, t!("Cabeça", "Head"), head, COLORS[3], draft.def.head.is_none()) {
        let marked = draft.def.head.and_then(|p| p.y).map(|_| y);
        draft.def.head = Some(Head { x, y: marked });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_moves_and_stretches_by_whole_pixels() {
        let h = Hitbox { x: 4.0, y: 4.0, width: 10.0, height: 20.0 };
        assert_eq!(moved(h, [0, 0], vec2(2.4, -5.6)), Hitbox { x: 6.0, y: -2.0, ..h });
        assert_eq!(moved(h, [1, 0], vec2(3.0, 9.0)), Hitbox { width: 13.0, ..h });
        assert_eq!(moved(h, [-1, 1], vec2(3.0, 9.0)), Hitbox { x: 7.0, width: 7.0, height: 29.0, ..h });
        // Passando do lado oposto, para em 1 pixel.
        assert_eq!(moved(h, [-1, -1], vec2(99.0, 99.0)), Hitbox { x: 13.0, y: 23.0, width: 1.0, height: 1.0 });
        assert_eq!(moved(h, [1, 1], vec2(-99.0, -99.0)), Hitbox { width: 1.0, height: 1.0, ..h });
        assert!(touches(h, [32, 32]) && !touches(Hitbox { x: 32.0, ..h }, [32, 32]));
    }
}
