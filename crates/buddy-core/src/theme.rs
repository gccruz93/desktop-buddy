//! A aparência que o app dá às nossas janelas: cores, fonte, textos e, se
//! quiser, imagens no lugar dos controles desenhados por nós.

use std::sync::{Arc, OnceLock};

use egui::{Color32, ColorImage, Id, Mesh, Rect, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2};

use crate::cursors::{self, Cursors};

/// Vermelho, verde e azul.
pub type Rgb = [u8; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub colors: Colors,
    /// Quanto arredondar os cantos: 1 = o do motor, 0 = cantos retos.
    pub roundness: f32,
    /// Altura da barra de título, em pixels a 100%.
    pub title_height: f32,
    pub font: Font,
    pub speech: Speech,
    pub texts: Texts,
    /// Os mesmos, em inglês.
    pub texts_en: Texts,
    /// As imagens do app no lugar do que o motor desenha.
    pub skin: Option<Skin>,
    /// Os do app no lugar dos do Windows.
    pub cursors: Option<Cursors>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub ink: Rgb,
    /// Texto secundário.
    pub muted: Rgb,
    /// Contornos e divisas.
    pub line: Rgb,
    pub background: Rgb,
    /// O fundo dos quadros com as opções.
    pub card: Rgb,
    /// O que está ligado, e o botão principal.
    pub accent: Rgb,
    /// O principal com o mouse em cima.
    pub accent_dark: Rgb,
    /// Fundo do que está escolhido.
    pub accent_soft: Rgb,
    /// Texto sobre `accent`.
    pub on_accent: Rgb,
    pub button: Rgb,
    pub button_hover: Rgb,
    /// O trilho dos controles deslizantes.
    pub track: Rgb,
    pub switch_off: Rgb,
    /// Sair do app.
    pub danger: Rgb,
}

/// O quadro do que os buddies dizem: vermelho, verde, azul e opacidade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speech {
    pub ink: Rgb,
    pub fill: [u8; 4],
    /// O contorno.
    pub line: [u8; 4],
}

/// Arquivos da pasta de fontes do Windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub regular: &'static str,
    pub bold: &'static str,
    /// O nome da família no Windows, para o que se escreve na tela.
    pub face: &'static str,
    /// Quanto descer (ou subir, se negativo) o texto, em alturas de linha.
    pub shift: f32,
}

/// Como o app chama os seus buddies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Texts {
    /// No meio da frase e no singular: "buddy".
    pub one: &'static str,
    /// Como título e no plural: "Buddies".
    pub many: &'static str,
    /// Acima da lista de quem se pode chamar.
    pub call: &'static str,
    /// O que liga e desliga as [`Sayings`](crate::Sayings).
    pub talk: &'static str,
    /// O botão que faz alguém falar na hora.
    pub tell: &'static str,
}

/// Uma imagem PNG que estica pelo meio: as bordas (esquerda, cima, direita e
/// baixo, em pixels dela) ficam do tamanho que são.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub png: &'static [u8],
    pub border: [u32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skin {
    /// Pixels da tela por pixel das imagens, a 100%.
    pub scale: f32,
    pub title: Piece,
    pub footer: Piece,
    pub button: Piece,
    /// Com o mouse em cima; também é o botão principal.
    pub button_over: Piece,
    /// Apertado ou ligado.
    pub button_on: Piece,
    pub button_off: Piece,
    pub tab: Piece,
    pub tab_on: Piece,
    /// Do tamanho que são, sem esticar: ver [`Piece::border`] zerada.
    pub close: Piece,
    pub close_over: Piece,
    pub check: Piece,
    pub check_on: Piece,
    /// Atrás do desenho de cada buddy da lista.
    pub slot: Piece,
    /// Onde se escreve, e atrás dos números.
    pub field: Piece,
    /// O quadro das opções e de cada buddy da lista.
    pub panel: Piece,
    /// O do buddy com o mouse em cima.
    pub panel_over: Piece,
    /// O trilho e o botão dos controles deslizantes.
    pub rail: Piece,
    pub knob: Piece,
    /// No lugar do − e do +.
    pub less: Piece,
    pub more: Piece,
}

impl Theme {
    /// Os textos no idioma do app.
    pub fn words(&self) -> &Texts {
        if crate::lang::english() { &self.texts_en } else { &self.texts }
    }

    /// A aparência do motor.
    pub const DEFAULT: Self = Self {
        colors: Colors {
            ink: [0x1d, 0x2b, 0x24],
            muted: [0x5b, 0x6b, 0x62],
            line: [0xdb, 0xe3, 0xdc],
            background: [0xf7, 0xf9, 0xf5],
            card: [0xff, 0xff, 0xff],
            accent: [0x2f, 0x8f, 0x4e],
            accent_dark: [0x27, 0x7a, 0x42],
            accent_soft: [0xe0, 0xf1, 0xe2],
            on_accent: [0xff, 0xff, 0xff],
            button: [0xed, 0xf1, 0xec],
            button_hover: [0xe0, 0xe7, 0xdf],
            track: [0xc7, 0xd1, 0xc9],
            switch_off: [0x84, 0x93, 0x8a],
            danger: [0xa8, 0x36, 0x2a],
        },
        roundness: 1.0,
        title_height: 42.0,
        // A Segoe UI sobra mais em cima: sem isto o texto fica abaixo do meio.
        font: Font { regular: "segoeui.ttf", bold: "seguisb.ttf", face: "Segoe UI", shift: -0.1 },
        speech: Speech { ink: [0x1d, 0x2b, 0x24], fill: [0xff, 0xff, 0xff, 0xf5], line: [0x5b, 0x6b, 0x62, 0xff] },
        texts: Texts {
            one: "buddy",
            many: "Buddies",
            call: "Chamar um buddy",
            talk: "Puxar conversa",
            tell: "Puxar conversa agora",
        },
        texts_en: Texts {
            one: "buddy",
            many: "Buddies",
            call: "Call a buddy",
            talk: "Small talk",
            tell: "Say something",
        },
        skin: None,
        cursors: None,
    };
}

impl Default for Theme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// As cores como o egui as usa.
pub struct Palette {
    pub ink: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub background: Color32,
    pub card: Color32,
    pub accent: Color32,
    pub accent_dark: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    pub track: Color32,
    pub switch_off: Color32,
    pub danger: Color32,
}

static THEME: OnceLock<Theme> = OnceLock::new();
static PALETTE: OnceLock<Palette> = OnceLock::new();

/// Só vale antes da primeira janela.
pub fn install(theme: Theme) -> Result<(), String> {
    check_theme(&theme)?;
    let _ = THEME.set(theme);
    Ok(())
}

pub fn theme() -> &'static Theme {
    THEME.get_or_init(Theme::default)
}

pub fn colors() -> &'static Palette {
    PALETTE.get_or_init(|| {
        let c = &theme().colors;
        let rgb = |[r, g, b]: Rgb| Color32::from_rgb(r, g, b);
        Palette {
            ink: rgb(c.ink),
            muted: rgb(c.muted),
            line: rgb(c.line),
            background: rgb(c.background),
            card: rgb(c.card),
            accent: rgb(c.accent),
            accent_dark: rgb(c.accent_dark),
            accent_soft: rgb(c.accent_soft),
            on_accent: rgb(c.on_accent),
            button: rgb(c.button),
            button_hover: rgb(c.button_hover),
            track: rgb(c.track),
            switch_off: rgb(c.switch_off),
            danger: rgb(c.danger),
        }
    })
}

/// Um raio do motor na medida do tema.
pub fn round(radius: f32) -> f32 {
    radius * theme().roundness
}

/// Para os testes de cada app: as imagens abrem e as bordas cabem nelas?
pub fn check_theme(theme: &Theme) -> Result<(), String> {
    if let Some(cursors) = &theme.cursors {
        cursors::check(cursors)?;
    }
    let Some(skin) = &theme.skin else { return Ok(()) };
    if skin.scale.is_nan() || skin.scale <= 0.0 {
        return Err(t!("skin.scale precisa ser maior que 0", "skin.scale must be greater than 0").into());
    }
    pieces(skin).iter().try_for_each(|(name, piece)| {
        let image = decode(piece).map_err(|e| format!("{name}: {e}"))?;
        let [left, top, right, bottom] = piece.border.map(|b| b as usize);
        if left + right >= image.width() || top + bottom >= image.height() {
            return Err(tf!(
                "{name}: as bordas precisam deixar um meio para esticar",
                "{name}: the borders must leave a middle to stretch"
            ));
        }
        Ok(())
    })
}

fn pieces(s: &Skin) -> [(&'static str, Piece); 20] {
    [
        ("title", s.title),
        ("footer", s.footer),
        ("button", s.button),
        ("button_over", s.button_over),
        ("button_on", s.button_on),
        ("button_off", s.button_off),
        ("tab", s.tab),
        ("tab_on", s.tab_on),
        ("close", s.close),
        ("close_over", s.close_over),
        ("check", s.check),
        ("check_on", s.check_on),
        ("slot", s.slot),
        ("field", s.field),
        ("panel", s.panel),
        ("panel_over", s.panel_over),
        ("rail", s.rail),
        ("knob", s.knob),
        ("less", s.less),
        ("more", s.more),
    ]
}

fn decode(piece: &Piece) -> Result<ColorImage, String> {
    let image = image::load_from_memory(piece.png).map_err(|e| e.to_string())?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// Uma imagem já na GPU.
pub struct Image {
    texture: TextureHandle,
    border: [f32; 4],
    scale: f32,
}

/// As imagens do tema numa janela.
pub struct Images {
    pub title: Image,
    pub footer: Image,
    pub button: Image,
    pub button_over: Image,
    pub button_on: Image,
    pub button_off: Image,
    pub tab: Image,
    pub tab_on: Image,
    pub close: Image,
    pub close_over: Image,
    pub check: Image,
    pub check_on: Image,
    pub slot: Image,
    pub field: Image,
    pub panel: Image,
    pub panel_over: Image,
    pub rail: Image,
    pub knob: Image,
    pub less: Image,
    pub more: Image,
}

/// As imagens do tema, se ele tiver: carregadas no primeiro uso de cada janela
/// e soltas com ela.
pub fn images(ui: &Ui) -> Option<Arc<Images>> {
    let skin = theme().skin.as_ref()?;
    let (ctx, id) = (ui.ctx(), Id::unique("imagens do tema"));
    if let Some(images) = ctx.data(|d| d.get_temp::<Arc<Images>>(id)) {
        return Some(images);
    }
    let load = |piece: Piece| {
        // `install` já conferiu todas.
        let image = decode(&piece).unwrap_or_default();
        Image {
            texture: ctx.load_texture("tema", image, TextureOptions::NEAREST),
            border: piece.border.map(|b| b as f32),
            scale: skin.scale,
        }
    };
    let images = Arc::new(Images {
        title: load(skin.title),
        footer: load(skin.footer),
        button: load(skin.button),
        button_over: load(skin.button_over),
        button_on: load(skin.button_on),
        button_off: load(skin.button_off),
        tab: load(skin.tab),
        tab_on: load(skin.tab_on),
        close: load(skin.close),
        close_over: load(skin.close_over),
        check: load(skin.check),
        check_on: load(skin.check_on),
        slot: load(skin.slot),
        field: load(skin.field),
        panel: load(skin.panel),
        panel_over: load(skin.panel_over),
        rail: load(skin.rail),
        knob: load(skin.knob),
        less: load(skin.less),
        more: load(skin.more),
    });
    ctx.data_mut(|d| d.insert_temp(id, images.clone()));
    Some(images)
}

impl Image {
    /// Cobre `rect`, esticando só o meio.
    pub fn fill(&self, ui: &Ui, rect: Rect) {
        ui.painter().add(self.filling(rect));
    }

    /// O mesmo, para pôr depois no lugar de outra forma.
    pub fn filling(&self, rect: Rect) -> Mesh {
        let [w, h] = self.texture.resolution().map(|v| v as f32);
        stretched(self.texture.id(), [w, h], self.border, self.scale, rect)
    }

    /// O tamanho na janela.
    pub fn size(&self) -> Vec2 {
        self.texture.resolution_vec2() * self.scale
    }

    /// Do tamanho que é, no meio de `rect`.
    pub fn center(&self, ui: &Ui, rect: Rect) {
        self.tinted(ui, rect, Color32::WHITE);
    }

    pub fn tinted(&self, ui: &Ui, rect: Rect, tint: Color32) {
        let zoom = ui.ctx().pixels_per_point();
        let size = self.size();
        let corner = (rect.center() - size / 2.0) * zoom;
        let rect = Rect::from_min_size(pos2(corner.x.round(), corner.y.round()) / zoom, size);
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(self.texture.id(), rect, whole, tint);
    }
}

/// Os nove pedaços de uma imagem de `size` pixels: cantos inteiros, lados
/// esticados numa direção e o meio nas duas.
fn stretched(texture: TextureId, size: [f32; 2], border: [f32; 4], scale: f32, rect: Rect) -> Mesh {
    // Num espaço menor que as bordas, elas encolhem juntas.
    let axis = |start: f32, end: f32, first: f32, last: f32, whole: f32| {
        let shrink = ((end - start) / ((first + last) * scale).max(1.0)).min(1.0) * scale;
        ([start, start + first * shrink, end - last * shrink, end], [0.0, first / whole, 1.0 - last / whole, 1.0])
    };
    let (xs, us) = axis(rect.left(), rect.right(), border[0], border[2], size[0]);
    let (ys, vs) = axis(rect.top(), rect.bottom(), border[1], border[3], size[1]);
    let mut mesh = Mesh::with_texture(texture);
    for row in 0..3 {
        for col in 0..3 {
            let place = Rect::from_min_max(pos2(xs[col], ys[row]), pos2(xs[col + 1], ys[row + 1]));
            if place.width() > 0.0 && place.height() > 0.0 {
                // Recuo mínimo para não pegar o pixel do pedaço vizinho.
                let inset = vec2(0.01 / size[0], 0.01 / size[1]);
                let uv = Rect::from_min_max(pos2(us[col], vs[row]), pos2(us[col + 1], vs[row + 1]));
                mesh.add_rect_with_uv(place, uv.shrink2(inset), Color32::WHITE);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_middle_stretches() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 40.0));
        let mesh = stretched(TextureId::default(), [12.0, 20.0], [3.0, 4.0, 5.0, 4.0], 2.0, rect);
        assert_eq!(mesh.vertices.len(), 9 * 4);
        let columns: Vec<f32> = (0..3).map(|i| mesh.vertices[i * 4].pos.x).collect();
        assert_eq!(columns, [10.0, 16.0, 100.0]);
        assert_eq!(mesh.calc_bounds(), rect);
        // Menor que as bordas, nada passa do lugar.
        let tiny = Rect::from_min_size(pos2(0.0, 0.0), vec2(8.0, 4.0));
        let mesh = stretched(TextureId::default(), [12.0, 20.0], [3.0, 4.0, 5.0, 4.0], 2.0, tiny);
        assert!(tiny.expand(0.001).contains_rect(mesh.calc_bounds()));
    }

    #[test]
    fn a_broken_skin_is_refused() {
        let mut png = Vec::new();
        let image = image::RgbaImage::new(4, 4);
        image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let png: &'static [u8] = png.leak();
        let with = |border, button: &'static [u8]| {
            let piece = Piece { png, border };
            let skin = Skin {
                scale: 1.0,
                title: piece,
                footer: piece,
                button: Piece { png: button, border },
                button_over: piece,
                button_on: piece,
                button_off: piece,
                tab: piece,
                tab_on: piece,
                close: piece,
                close_over: piece,
                check: piece,
                check_on: piece,
                slot: piece,
                field: piece,
                panel: piece,
                panel_over: piece,
                rail: piece,
                knob: piece,
                less: piece,
                more: piece,
            };
            check_theme(&Theme { skin: Some(skin), ..Theme::DEFAULT })
        };
        assert_eq!(with([1, 1, 1, 1], png), Ok(()));
        assert!(with([2, 1, 2, 1], png).unwrap_err().starts_with("title"));
        assert!(with([1, 1, 1, 1], b"nada").unwrap_err().starts_with("button"));
    }
}
