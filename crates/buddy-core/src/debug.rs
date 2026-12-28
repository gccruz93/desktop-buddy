//! *Mostrar área clicável* (configurações): pinta por cima de cada buddy a
//! silhueta que conta no clique (ciano) e a `hitbox`, se houver (amarelo), para
//! acertar os valores do `buddy.json` no olho.

use image::{Rgba, RgbaImage};

use crate::config::{BuddyDef, BuddyKind, Hitbox};
use crate::scene::{Instance, Sheet, clickable};

const SILHOUETTE: [u8; 3] = [0, 230, 255];
const HITBOX: [u8; 3] = [255, 210, 0];
/// Opacidade do contorno e do miolo.
const EDGE: u8 = 235;
const FILL: u8 = 70;
/// Pixels da textura da pílula por pixel do quadro, e o lado máximo dela.
const PILL_DETAIL: f32 = 8.0;
const PILL_MAX_SIDE: f32 = 512.0;

/// Pinta os pontos em que `inside` vale, com o contorno mais forte.
fn paint(width: u32, height: u32, color: [u8; 3], inside: impl Fn(i64, i64) -> bool) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as i64, y as i64);
        let [r, g, b] = color;
        if !inside(x, y) {
            return Rgba([0; 4]);
        }
        let around = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        Rgba([r, g, b, if around.iter().all(|&(x, y)| inside(x, y)) { FILL } else { EDGE }])
    })
}

/// Mesmo tamanho do sheet, para ser desenhada com o mesmo recorte.
/// `frame` = largura e altura de cada quadro.
pub fn silhouette(sheet: &RgbaImage, frame: [u32; 2]) -> RgbaImage {
    let (w, h) = sheet.dimensions();
    let [fw, fh] = frame.map(i64::from);
    let hit = |x: i64, y: i64| clickable(sheet.get_pixel(x as u32, y as u32));
    RgbaImage::from_fn(w, h, |x, y| {
        // Cada quadro é pintado sozinho: o vizinho não emenda no contorno.
        let (x, y) = (x as i64, y as i64);
        if !hit(x, y) {
            return Rgba([0; 4]);
        }
        let same_frame =
            |a: i64, b: i64| a >= 0 && b >= 0 && a < w as i64 && b < h as i64 && (a / fw, b / fh) == (x / fw, y / fh);
        let around = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        let [r, g, b] = SILHOUETTE;
        Rgba([r, g, b, if around.iter().all(|&(a, b)| same_frame(a, b) && hit(a, b)) { FILL } else { EDGE }])
    })
}

fn pill(area: Hitbox) -> RgbaImage {
    let detail = PILL_DETAIL.min(PILL_MAX_SIDE / area.width.max(area.height));
    let side = |len: f32| ((len * detail).round() as u32).max(1);
    let (w, h) = (side(area.width), side(area.height));
    paint(w, h, HITBOX, |x, y| {
        let at = |i: i64, count: u32, start: f32, len: f32| start + (i as f32 + 0.5) / count as f32 * len;
        area.contains([at(x, w, area.x, area.width), at(y, h, area.y, area.height)])
    })
}

/// A textura das silhuetas de um tipo.
pub fn outline_sheet(kind: &BuddyKind) -> RgbaImage {
    silhouette(&kind.sheet, [kind.def.frames.width, kind.def.frames.height])
}

pub fn pill_sheet(kind: &BuddyKind) -> RgbaImage {
    kind.def.hitbox.map_or_else(|| RgbaImage::new(1, 1), pill)
}

/// O que desenhar sobre `sprite`.
pub fn marks(kind: usize, def: &BuddyDef, sprite: Instance) -> Vec<(Sheet, Instance)> {
    let frame = [def.frames.width as f32, def.frames.height as f32];
    let hitbox = def.hitbox.map(|area| (Sheet::Pill(kind), sprite.over(area, frame)));
    [(Sheet::Outline(kind), sprite)].into_iter().chain(hitbox).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_is_round_with_a_strong_outline() {
        let img = pill(Hitbox { x: -4.0, y: 2.0, width: 24.0, height: 12.0 });
        assert_eq!(img.dimensions(), (192, 96));
        let alpha = |x, y| img.get_pixel(x, y)[3];
        assert_eq!((alpha(0, 0), alpha(0, 48), alpha(96, 0), alpha(96, 48)), (0, EDGE, EDGE, FILL));
    }

    #[test]
    fn silhouette_outlines_each_frame_on_its_own() {
        // Dois quadros 4x4 totalmente opacos, um colado no outro.
        let img = silhouette(&RgbaImage::from_pixel(8, 4, Rgba([9, 9, 9, 255])), [4, 4]);
        let row: Vec<u8> = (0..8).map(|x| img.get_pixel(x, 1)[3]).collect();
        assert_eq!(row, [EDGE, FILL, FILL, EDGE, EDGE, FILL, FILL, EDGE]);
    }
}
