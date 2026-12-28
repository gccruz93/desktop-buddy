//! O que acompanha um buddy na tela: balões ("!", "?" e "zzz") e o chapéu da
//! época. Tudo sai do sprite do momento, então segue cada quadro da animação.

use crate::art::Icon;
use crate::buddy::{Balloon, Rect};
use image::RgbaImage;

use crate::config::{Anchor, BuddyKind, Head, Hitbox};
use crate::scene::{Instance, clickable};

/// Pixels da tela por pixel do desenho, a 100%.
pub const ICON_SCALE: f32 = 3.0;
/// Quantos pixels do quadro o chapéu afunda na cabeça.
const HAT_SINK: f32 = 2.0;
/// Quanto o balão sobe para não cobrir o chapéu, em pixels a 100%.
pub const HAT_LIFT: f32 = 22.0;
/// Colunas para cada lado olhadas para achar o alto da cabeça.
const HEAD_REACH: i32 = 6;
/// Largura de quadro para a qual os chapéus foram desenhados.
const HAT_FRAME: f32 = 32.0;

/// Direção "para cima" do buddy na tela: para longe da borda dele.
pub fn up(anchor: Anchor) -> [f32; 2] {
    match anchor {
        Anchor::Bottom => [0.0, -1.0],
        Anchor::Top => [0.0, 1.0],
        Anchor::Left => [1.0, 0.0],
        Anchor::Right => [-1.0, 0.0],
    }
}

/// Chapéu do mês, se houver.
pub fn hat_of(month: u32) -> Option<Icon> {
    match month {
        6 => Some(Icon::StrawHat),
        10 => Some(Icon::Pumpkin),
        12 => Some(Icon::SantaHat),
        _ => None,
    }
}

/// O alto do desenho em volta da coluna `x` do quadro que começa em `corner`,
/// em pixels do quadro. Vale a altura do meio entre as colunas: antena e
/// orelhas são mais finas que a cabeça e não contam.
pub fn head_top(sheet: &RgbaImage, [fw, fh]: [u32; 2], [left, top]: [u32; 2], x: f32) -> f32 {
    let reach = (HEAD_REACH as f32 * hat_scale(fw)) as i32;
    let mut tops: Vec<u32> = (x as i32 - reach..=x as i32 + reach)
        .filter(|c| (0..fw as i32).contains(c))
        .filter_map(|c| (0..fh).find(|&y| clickable(sheet.get_pixel(left + c as u32, top + y))))
        .collect();
    tops.sort_unstable();
    tops.get(tops.len() / 2).map_or(0.0, |&y| y as f32)
}

/// O alto da cabeça no quadro desenhado agora, em pixels do quadro: o ponto
/// `marked`, com o que faltar nele achado pelo desenho.
fn head(kind: &BuddyKind, sprite: &Instance, marked: Option<Head>) -> [f32; 2] {
    let (fw, fh) = (kind.def.frames.width, kind.def.frames.height);
    let (sw, sh) = kind.sheet.dimensions();
    let corner = [(sprite.uv[0] * sw as f32).round() as u32, (sprite.uv[1] * sh as f32).round() as u32];
    let x = marked.map_or(fw as f32 / 2.0, |h| h.x);
    let y = marked.and_then(|h| h.y);
    [x, y.unwrap_or_else(|| head_top(&kind.sheet, [fw, fh], corner, x))]
}

/// Onde a cabeça está na tela. Girando no ar, o ponto não dá voltas em torno
/// do buddy.
pub fn head_on_screen(kind: &BuddyKind, sprite: &Instance, marked: Option<Head>) -> [f32; 2] {
    let frames = &kind.def.frames;
    let [x, top] = head(kind, sprite, marked);
    let dot = Instance { angle: 0.0, ..*sprite }.over(
        Hitbox { x: x - 0.5, y: top - 0.5, width: 1.0, height: 1.0 },
        [frames.width as f32, frames.height as f32],
    );
    std::array::from_fn(|i| dot.pos[i] + dot.size[i] * 0.5)
}

/// Quadros maiores ganham chapéus maiores, sempre em múltiplos inteiros.
fn hat_scale(frame_width: u32) -> f32 {
    (frame_width as f32 / HAT_FRAME).round().max(1.0)
}

/// O chapéu na cabeça, girando e espelhando com o sprite.
pub fn hat(icon: Icon, kind: &BuddyKind, sprite: &Instance, marked: Option<Head>) -> Instance {
    let (frames, [x, top]) = (&kind.def.frames, head(kind, sprite, marked));
    let scale = hat_scale(frames.width);
    let [width, height] = icon.size().map(|c| c * scale);
    let x = (x - width * 0.5).round();
    let area = Hitbox { x, y: top + HAT_SINK * scale - height, width, height };
    Instance { uv: icon.uv(), ..sprite.over(area, [frames.width as f32, frames.height as f32]) }
}

/// Uma imagem de `size` pixels da tela, em pé, com a borda de baixo a `rise`
/// pixels (a 100%) da cabeça.
pub fn plate(size: [f32; 2], head: [f32; 2], anchor: Anchor, alpha: f32, dpi: f32, rise: f32) -> Instance {
    let up = up(anchor);
    let pos = std::array::from_fn(|i| {
        let center = head[i] + up[i] * (rise * dpi + size[i] * 0.5);
        (center - size[i] * 0.5).round()
    });
    Instance { pos, size, uv: [0.0, 0.0, 1.0, 1.0], turns: 0, flip: 0, angle: 0.0, alpha }
}

/// Traz uma imagem em pé para dentro de `area`.
pub fn keep_inside(plate: &mut Instance, area: Rect) {
    let ends = [[area.left, area.right], [area.top, area.bottom]];
    for (i, [low, high]) in ends.into_iter().enumerate() {
        plate.pos[i] = plate.pos[i].min(high - plate.size[i]).max(low);
    }
}

/// Os desenhos de um balão sobre a cabeça, que está em `head` na tela, `lift`
/// pixels acima do normal (por causa do chapéu ou do nome), sempre em pé para
/// dar para ler.
pub fn balloon(balloon: Balloon, head: [f32; 2], anchor: Anchor, alpha: f32, dpi: f32, lift: f32) -> Vec<Instance> {
    let up = up(anchor);
    let place = |rise: f32, aside: f32| -> [f32; 2] {
        // Para o lado: direita no chão e no teto, para cima nas paredes.
        let side = if up[0] == 0.0 { [1.0, 0.0] } else { [0.0, -1.0] };
        std::array::from_fn(|i| head[i] + (up[i] * (rise + lift) + side[i] * aside) * dpi)
    };
    // Um desenho maior que o do motor sobe mais, para não cobrir a cabeça.
    let clear = |icon: Icon| if up[0] == 0.0 { icon.overhang()[1] } else { icon.overhang()[0] } * ICON_SCALE;
    let steadily = |icon: Icon, age: f32| icon.looped(age, place(26.0 + clear(icon), 0.0), ICON_SCALE * dpi, alpha);
    match balloon {
        Balloon::Cue { icon, age } => {
            // Salta para fora e depois só some.
            let rise = 14.0 + 12.0 * (age / 0.12).min(1.0);
            let fade = ((Balloon::cue_secs(icon) - age) / 0.275).clamp(0.0, 1.0);
            vec![icon.once(age, place(rise + clear(icon), 0.0), ICON_SCALE * dpi, fade * alpha)]
        }
        Balloon::Grumpy { age } => vec![steadily(Icon::Storm, age)],
        Balloon::Sweat { age } => vec![steadily(Icon::Sweat, age)],
        // Animado, um só já conta que ele dorme.
        Balloon::Zzz { age } if Icon::Zzz.animated() => vec![steadily(Icon::Zzz, age)],
        // Um "z" por vez, cada um maior e mais longe. São parados de propósito:
        // dormindo, a tela só é redesenhada quando algo muda.
        Balloon::Zzz { age } => {
            let [w, h] = Icon::Zzz.size();
            // Um "z" maior que o do motor (7 pixels) ganha espaço igual.
            let spread = (w.max(h) / 7.0).max(1.0);
            (0..age as u32 % 4)
                .map(|i| {
                    let i = i as f32;
                    let center = place((14.0 + 21.0 * i) * spread, (12.0 + 15.0 * i) * spread);
                    Icon::Zzz.at(center, (1.5 + 0.5 * i) * dpi, alpha)
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    /// Quadro 32x32 com uma cabeça larga em y=10 e uma antena até y=2.
    fn kind(anchor: &str) -> BuddyKind {
        let def = serde_json::from_str(&format!(
            r#"{{ "name": "T", "anchor": "{anchor}", "speed": 1, "steps": {{ "min": 1, "max": 1 }},
                 "frames": {{ "width": 32, "height": 32, "walk": {{ "row": 0, "count": 2, "fps": 1 }} }} }}"#
        ))
        .unwrap();
        let sheet = RgbaImage::from_fn(64, 32, |x, y| {
            let x = x % 32;
            let solid = (6..26).contains(&x) && y >= 10 || (15..18).contains(&x) && y >= 2;
            Rgba([9, 9, 9, if solid { 255 } else { 0 }])
        });
        BuddyKind { def, sheet, sounds: Default::default(), acts: Default::default(), folder: None }
    }

    /// Segundo quadro, a 3x, em (100, 200).
    fn sprite(turns: u32) -> Instance {
        Instance {
            pos: [100.0, 200.0],
            size: [96.0, 96.0],
            uv: [0.5, 0.0, 1.0, 1.0],
            turns,
            flip: 0,
            angle: 0.0,
            alpha: 1.0,
        }
    }

    #[test]
    fn a_marked_head_wins_over_the_drawing() {
        let (kind, sprite) = (kind("bottom"), sprite(0));
        let at = |x, y| head_on_screen(&kind, &sprite, Some(Head { x, y }));
        assert_eq!(head_on_screen(&kind, &sprite, None), [148.0, 230.0]);
        assert_eq!(at(10.0, None), [130.0, 230.0]);
        assert_eq!(at(10.0, Some(20.0)), [130.0, 260.0]);
    }

    #[test]
    fn the_hat_sits_on_the_head_not_on_the_antenna() {
        let hat = hat(Icon::SantaHat, &kind("bottom"), &sprite(0), None);
        assert_eq!(hat.size, [45.0, 30.0]);
        assert_eq!(hat.pos[1] + hat.size[1], 200.0 + (10.0 + HAT_SINK) * 3.0);
        assert!((hat.pos[0] + hat.size[0] / 2.0 - 148.0).abs() <= 3.0);
    }

    #[test]
    fn balloons_float_away_from_the_edge_and_stay_upright() {
        for (anchor, turns, axis, sign) in
            [("bottom", 0, 1, -1.0), ("left", 1, 0, 1.0), ("top", 2, 1, 1.0), ("right", 3, 0, -1.0)]
        {
            let (kind, sprite) = (kind(anchor), sprite(turns));
            for b in [
                Balloon::Cue { icon: Icon::Alert, age: 0.5 },
                Balloon::Zzz { age: 3.5 },
                Balloon::Grumpy { age: 0.5 },
                Balloon::Sweat { age: 0.5 },
            ] {
                let shown = balloon(b, head_on_screen(&kind, &sprite, None), kind.def.anchor, 1.0, 1.0, 0.0);
                assert_eq!(shown.len(), if matches!(b, Balloon::Zzz { .. }) { 3 } else { 1 });
                for i in shown {
                    let center = [i.pos[0] + i.size[0] / 2.0, i.pos[1] + i.size[1] / 2.0];
                    let middle = [148.0, 248.0];
                    assert!((center[axis] - middle[axis]) * sign > 20.0, "{anchor} {b:?}: {center:?}");
                    assert_eq!((i.turns, i.angle), (0, 0.0));
                }
            }
        }
        assert_eq!(balloon(Balloon::Zzz { age: 4.0 }, [0.0, 0.0], Anchor::Top, 1.0, 1.0, HAT_LIFT).len(), 0);
    }

    #[test]
    fn a_wide_plate_stays_on_the_screen() {
        let area = Rect { left: 100.0, top: 0.0, right: 1100.0, bottom: 600.0 };
        for (x, expected) in [(110.0, 100.0), (600.0, 500.0), (1090.0, 900.0)] {
            let mut p = plate([200.0, 50.0], [x, 300.0], Anchor::Bottom, 1.0, 1.0, 0.0);
            keep_inside(&mut p, area);
            assert_eq!(p.pos, [expected, 250.0]);
        }
    }

    #[test]
    fn hats_only_in_season() {
        assert_eq!([6, 10, 12].map(hat_of), [Some(Icon::StrawHat), Some(Icon::Pumpkin), Some(Icon::SantaHat)]);
        assert_eq!(hat_of(3), None);
    }
}
