//! Lista de sprites a desenhar em um quadro, de trás para a frente. Cada um
//! diz de qual sprite sheet da GPU ele sai.

use bytemuck::{Pod, Zeroable};
use image::{Rgba, RgbaImage};

use crate::buddy::Rect;
use crate::config::{Act, Hitbox};

/// Um sprite. O layout precisa ser igual ao do `Draw` no `shader.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Instance {
    /// Canto superior esquerdo e tamanho na tela (pixels da área virtual).
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// Retângulo do quadro no sheet: (u0, v0, u1, v1).
    pub uv: [f32; 4],
    /// Rotação em quartos de volta no sentido horário (0..=3).
    pub turns: u32,
    /// 1 = espelhado na horizontal (antes da rotação).
    pub flip: u32,
    /// Giro livre em radianos (sentido horário), em torno do centro.
    pub angle: f32,
    /// Opacidade 0..=1 (para aparecer e sumir suavemente).
    pub alpha: f32,
}

/// Alfa mínimo do sheet para o pixel contar no clique (ignora halos quase
/// invisíveis sem deixar buddies translúcidos impossíveis de pegar).
const HIT_ALPHA: u8 = 32;
/// O pixel do sheet conta no clique?
pub fn clickable(pixel: &Rgba<u8>) -> bool {
    pixel[3] >= HIT_ALPHA
}

/// Folga em volta da silhueta, em pixels da tela.
const HIT_SLACK: f32 = 1.0;

impl Instance {
    /// Algum pedaço do sprite pode aparecer em `area`? Girado, conta o círculo
    /// em volta dele: na dúvida, sim.
    pub fn touches(&self, area: Rect) -> bool {
        let half = self.size.map(|s| s * 0.5);
        let reach = if self.angle == 0.0 { half } else { [half[0].hypot(half[1]); 2] };
        let center = [self.pos[0] + half[0], self.pos[1] + half[1]];
        center[0] + reach[0] > area.left
            && center[0] - reach[0] < area.right
            && center[1] + reach[1] > area.top
            && center[1] - reach[1] < area.bottom
    }

    /// O cursor está em cima de um pixel visível do sprite (ou colado nele)?
    pub fn hit(&self, sheet: &RgbaImage, cursor: [f32; 2]) -> bool {
        let offsets = [0.0, -HIT_SLACK, HIT_SLACK];
        offsets.iter().any(|dx| {
            offsets.iter().any(|dy| {
                // Como a GPU, amostra no centro do pixel.
                let p = [cursor[0] + 0.5 + dx, cursor[1] + 0.5 + dy];
                self.texel(p, sheet.dimensions()).is_some_and(|(x, y)| clickable(sheet.get_pixel(x, y)))
            })
        })
    }

    /// O cursor está dentro da pílula `area`? Ela acompanha rotação, espelho e
    /// giro, e pode passar das bordas do quadro (`frame` = tamanho dele no sheet).
    pub fn hit_pill(&self, area: Hitbox, frame: [f32; 2], cursor: [f32; 2]) -> bool {
        let [s, t] = self.frame_point([cursor[0] + 0.5, cursor[1] + 0.5]);
        area.contains([s * frame[0], t * frame[1]])
    }

    /// Um sprite que cobre a `area` do quadro (`frame` = tamanho dele no sheet)
    /// na mesma rotação, espelho e giro: é o que a [`Instance::hit_pill`] testa.
    pub fn over(&self, area: Hitbox, frame: [f32; 2]) -> Instance {
        // Centro da área no quadro, de -0.5 a 0.5 a partir do meio.
        let s = (area.x + area.width * 0.5) / frame[0] - 0.5;
        let t = (area.y + area.height * 0.5) / frame[1] - 0.5;
        let s = if self.flip != 0 { -s } else { s };
        let (fw, fh) = (area.width / frame[0], area.height / frame[1]);
        // Quartos de volta: o inverso do `frame_point`.
        let ([qx, qy], [w, h]) = match self.turns {
            1 => ([-t, s], [fh, fw]),
            2 => ([-s, -t], [fw, fh]),
            3 => ([t, -s], [fh, fw]),
            _ => ([s, t], [fw, fh]),
        };
        let (sin, cos) = self.angle.sin_cos();
        let (x, y) = (qx * self.size[0], qy * self.size[1]);
        let center = [
            self.pos[0] + self.size[0] * 0.5 + x * cos - y * sin,
            self.pos[1] + self.size[1] * 0.5 + x * sin + y * cos,
        ];
        let size = [w * self.size[0], h * self.size[1]];
        let pos = [center[0] - size[0] * 0.5, center[1] - size[1] * 0.5];
        Instance { pos, size, uv: [0.0, 0.0, 1.0, 1.0], ..*self }
    }

    /// Pixel do sheet desenhado no ponto `p` da tela; `None` fora do quadrado.
    fn texel(&self, p: [f32; 2], (sw, sh): (u32, u32)) -> Option<(u32, u32)> {
        let [s, t] = self.frame_point(p);
        if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
            return None;
        }
        let [u0, v0, u1, v1] = self.uv;
        let tx = ((u0 + (u1 - u0) * s) * sw as f32) as u32;
        let ty = ((v0 + (v1 - v0) * t) * sh as f32) as u32;
        Some((tx.min(sw - 1), ty.min(sh - 1)))
    }

    /// Ponto `p` da tela em coordenadas do quadro no sheet: (0,0) em cima à
    /// esquerda, (1,1) embaixo à direita; fora disso, fora do quadro.
    /// É o caminho inverso do `vs_main` do `shader.wgsl`: mudou lá, muda aqui.
    fn frame_point(&self, p: [f32; 2]) -> [f32; 2] {
        // Desfaz o giro livre em torno do centro.
        let x = p[0] - self.pos[0] - self.size[0] * 0.5;
        let y = p[1] - self.pos[1] - self.size[1] * 0.5;
        let (sin, cos) = self.angle.sin_cos();
        let qx = (x * cos + y * sin) / self.size[0] + 0.5;
        let qy = (y * cos - x * sin) / self.size[1] + 0.5;
        // Quartos de volta e espelho.
        let (s, t) = match self.turns {
            1 => (qy, 1.0 - qx),
            2 => (1.0 - qx, 1.0 - qy),
            3 => (1.0 - qy, qx),
            _ => (qx, qy),
        };
        [if self.flip != 0 { 1.0 - s } else { s }, t]
    }
}

/// Cada textura da GPU. São feitas quando aparecem pela primeira vez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sheet {
    /// O sheet de um tipo de buddy, ou a versão dourada dele.
    Kind {
        kind: usize,
        golden: bool,
    },
    /// O de uma das animações com imagem própria.
    Act {
        kind: usize,
        act: Act,
        golden: bool,
    },
    /// Os desenhos pequenos do app.
    Icons,
    /// A área clicável: a silhueta, e a pílula da `hitbox`.
    Outline(usize),
    Pill(usize),
    /// O nome de um tipo, para um monitor desta escala (em %).
    Name {
        kind: usize,
        scale: u32,
    },
    /// Uma fala, pelo número da frase, para um monitor desta escala (em %).
    Speech {
        line: usize,
        scale: u32,
    },
    /// A barra de vida, em quantos vinte avos está.
    Health(u32),
}

#[derive(Default)]
pub struct Scene {
    sprites: Vec<(Sheet, Instance)>,
}

impl Scene {
    pub fn clear(&mut self) {
        self.sprites.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }

    /// Por cima de tudo o que já está na cena.
    pub fn push(&mut self, sheet: Sheet, instance: Instance) {
        self.sprites.push((sheet, instance));
    }

    /// (sheet, sprite), na ordem de desenho.
    pub fn sprites(&self) -> &[(Sheet, Instance)] {
        &self.sprites
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::f32::consts::PI;

    /// Sheet de dois quadros 4x3; só o canto superior direito do segundo é opaco.
    fn sheet() -> RgbaImage {
        let mut img = RgbaImage::new(8, 3);
        img.put_pixel(7, 0, Rgba([255, 255, 255, 255]));
        img
    }

    /// Segundo quadro ampliado 10x em (100, 200).
    fn instance(turns: u32, flip: u32, angle: f32) -> Instance {
        let size = if turns.is_multiple_of(2) { [40.0, 30.0] } else { [30.0, 40.0] };
        Instance { pos: [100.0, 200.0], size, uv: [0.5, 0.0, 1.0, 1.0], turns, flip, angle, alpha: 1.0 }
    }

    /// Confere que só pega no bloco 10x10 com canto em `block` (relativo a
    /// `pos`), mais a folga, varrendo todos os pixels em volta.
    fn assert_hits_only(i: Instance, block: [i32; 2]) {
        let img = sheet();
        let slack = HIT_SLACK as i32;
        let inside = |v: i32, start: i32| v >= start - slack && v < start + 10 + slack;
        for y in -20..60 {
            for x in -20..60 {
                let cursor = [i.pos[0] + x as f32, i.pos[1] + y as f32];
                let expected = inside(x, block[0]) && inside(y, block[1]);
                assert_eq!(i.hit(&img, cursor), expected, "{i:?} em ({x}, {y})");
            }
        }
    }

    #[test]
    fn hit_follows_each_rotation() {
        for (turns, block) in [(0, [30, 0]), (1, [20, 30]), (2, [0, 20]), (3, [0, 0])] {
            assert_hits_only(instance(turns, 0, 0.0), block);
        }
    }

    #[test]
    fn hit_follows_flip_in_each_rotation() {
        for (turns, block) in [(0, [0, 0]), (1, [20, 0]), (2, [30, 20]), (3, [0, 30])] {
            assert_hits_only(instance(turns, 1, 0.0), block);
        }
    }

    #[test]
    fn hit_follows_free_spin() {
        // Meia volta em torno do centro: o canto de cima à direita vai para
        // baixo à esquerda.
        assert_hits_only(instance(0, 0, PI), [0, 20]);
    }

    #[test]
    fn pill_follows_rotation_flip_and_spin() {
        // Pílula deitada na linha de cima do quadro 4x3, da coluna 2 até 1
        // pixel depois da borda direita.
        let pill = Hitbox { x: 2.0, y: 0.0, width: 3.0, height: 1.0 };
        let hit = |turns, flip, angle, x: f32, y: f32| {
            let i = instance(turns, flip, angle);
            i.hit_pill(pill, [4.0, 3.0], [i.pos[0] + x, i.pos[1] + y])
        };
        // (rotação, espelho, giro, dentro, dentro mas fora do quadro)
        for (turns, flip, angle, inside, beyond) in [
            (0, 0, 0.0, [30.0, 5.0], [47.0, 5.0]),
            (0, 1, 0.0, [10.0, 5.0], [-8.0, 5.0]),
            (0, 0, PI, [10.0, 25.0], [-8.0, 25.0]),
            (1, 0, 0.0, [25.0, 30.0], [25.0, 47.0]),
            (2, 0, 0.0, [10.0, 25.0], [-8.0, 25.0]),
            (3, 0, 0.0, [5.0, 10.0], [5.0, -8.0]),
        ] {
            for [x, y] in [inside, beyond] {
                assert!(hit(turns, flip, angle, x, y), "{turns} {flip} {angle}: ({x}, {y})");
            }
        }
        assert!(!hit(0, 0, 0.0, 10.0, 5.0)); // dentro do quadro, fora da pílula
        assert!(!hit(0, 0, 0.0, 20.0, 0.0)); // canto arredondado
        assert!(!hit(0, 0, 0.0, 51.0, 5.0));
    }

    #[test]
    fn the_drawn_pill_is_the_clickable_one() {
        // Pílula fora do centro: o desenho dela (`over`) tem de cair, em cada
        // rotação, espelho e giro, onde o clique é aceito.
        let pill = Hitbox { x: 2.0, y: -1.0, width: 3.0, height: 2.0 };
        for turns in 0..4 {
            for (flip, angle) in [(0, 0.0), (1, 0.0), (0, 0.7), (1, -2.0)] {
                let sprite = instance(turns, flip, angle);
                let drawn = sprite.over(pill, [4.0, 3.0]);
                for y in -60..100 {
                    for x in -60..100 {
                        let cursor = [sprite.pos[0] + x as f32, sprite.pos[1] + y as f32];
                        let [s, t] = drawn.frame_point([cursor[0] + 0.5, cursor[1] + 0.5]);
                        // Distância até a borda, para não brigar com arredondamento.
                        let p = [pill.x + s * pill.width, pill.y + t * pill.height];
                        let [near, far] = [0.01, -0.01].map(|d: f32| {
                            Hitbox {
                                x: pill.x - d,
                                y: pill.y - d,
                                width: pill.width + 2.0 * d,
                                height: pill.height + 2.0 * d,
                            }
                            .contains(p)
                        });
                        if near == far {
                            assert_eq!(
                                sprite.hit_pill(pill, [4.0, 3.0], cursor),
                                near,
                                "{turns} {flip} {angle} ({x}, {y})"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn touches_only_the_monitors_it_appears_on() {
        let left = Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 };
        let right = Rect { left: 1000.0, right: 2000.0, ..left };
        let at = |x: f32, angle: f32| Instance { pos: [x, 200.0], ..instance(0, 0, angle) };
        let on = |i: Instance| (i.touches(left), i.touches(right));
        assert_eq!(on(at(500.0, 0.0)), (true, false));
        assert_eq!(on(at(960.0, 0.0)), (true, false)); // encostado, ainda de um lado só
        assert_eq!(on(at(980.0, 0.0)), (true, true));
        assert_eq!(on(at(1000.0, 0.0)), (false, true));
        // Girando, as pontas passam do quadrado.
        assert_eq!(on(at(1002.0, 0.8)), (true, true));
    }

    #[test]
    fn faint_pixels_do_not_grab() {
        let mut img = sheet();
        img.put_pixel(7, 0, Rgba([255, 255, 255, HIT_ALPHA - 1]));
        assert!(!instance(0, 0, 0.0).hit(&img, [135.0, 205.0]));
    }
}
