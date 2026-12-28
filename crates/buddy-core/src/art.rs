//! Desenhos pequenos (coração, balões, bolinha e chapéus), todos numa
//! textura só, e a versão dourada dos buddies raros. Os desenhos vêm no motor,
//! e cada app pode trocar os que quiser ([`IconArt`]), inclusive por animados.

use std::sync::OnceLock;

use image::{Rgba, RgbaImage};

use crate::decor::ICON_SCALE;
use crate::scene::Instance;

/// Um dos desenhos pequenos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Carinho e encontros.
    Heart,
    /// "!" do susto.
    Alert,
    /// "?" ao ver o cursor.
    Question,
    /// Um "z" só; dormindo aparecem até três, cada um maior.
    Zzz,
    /// Nuvem de trovoada de quem está emburrado.
    Storm,
    /// Gota de suor: o computador está trabalhando muito.
    Sweat,
    /// Gira ao rolar: melhor redonda e num PNG quadrado.
    Ball,
    /// Dezembro.
    SantaHat,
    /// Junho.
    StrawHat,
    /// Outubro.
    Pumpkin,
    /// Um dos emotes do app (`AppInfo::emotes`), pelo lugar na lista.
    Emote(u8),
}

/// O desenho de um app no lugar de um dos do motor.
#[derive(Debug, Clone, Copy)]
pub struct IconArt {
    icon: Icon,
    png: &'static [u8],
    scale: f32,
    frames: u32,
    fps: f32,
}

impl IconArt {
    /// Um desenho parado: o PNG, sem margem em volta, com até 128 pixels por
    /// lado. `scale` são os pixels da tela por pixel do PNG, com o Windows a
    /// 100%. Os do motor usam 3. Nos chapéus, 3 = pixels do mesmo tamanho que
    /// os do buddy (num quadro de 32 pixels).
    pub const fn new(icon: Icon, png: &'static [u8], scale: f32) -> Self {
        Self { icon, png, scale, frames: 1, fps: 1.0 }
    }

    /// Um emote para a lista do app: cada buddy mostra um qualquer de vez em
    /// quando.
    pub const fn emote(png: &'static [u8], scale: f32) -> Self {
        Self::new(Icon::Emote(0), png, scale)
    }

    /// Animado: o PNG tem `frames` quadros do mesmo tamanho lado a lado (o
    /// limite de 128 pixels vale para cada um), tocados a `fps` por segundo.
    /// Só para o que aparece em cima da cabeça, não para a bolinha nem os
    /// chapéus.
    ///
    /// Coração, "!" e "?" tocam uma vez e ficam na tela até o fim da animação;
    /// `Storm`, `Sweat` e `Zzz` repetem enquanto durar o mau humor, o calor ou o
    /// sono.
    pub const fn animated(self, frames: u32, fps: f32) -> Self {
        Self { frames, fps, ..self }
    }
}

/// Na ordem em que ficam na textura.
const ALL: [Icon; 10] = [
    Icon::Heart,
    Icon::Alert,
    Icon::Question,
    Icon::Zzz,
    Icon::Storm,
    Icon::Sweat,
    Icon::Ball,
    Icon::SantaHat,
    Icon::StrawHat,
    Icon::Pumpkin,
];

/// Maior lado de um desenho trocado: todos cabem numa textura só.
const MAX_SIDE: u32 = 128;

/// Máximo de quadros de um desenho, pelo mesmo motivo.
const MAX_FRAMES: u32 = 64;
/// Largura a partir da qual a textura continua na linha de baixo.
const SHEET_WIDTH: u32 = 2048;

/// Um desenho dentro da textura.
#[derive(Debug, Clone)]
struct Entry {
    /// Tamanho em pixels de desenho ([`ICON_SCALE`] pixels da tela cada).
    size: [f32; 2],
    fps: f32,
    /// Onde está cada quadro.
    frames: Vec<[f32; 4]>,
}

/// Todos os desenhos, na ordem de [`ALL`].
struct IconSet {
    sheet: RgbaImage,
    entries: Vec<Entry>,
}

/// Escolhidos uma vez, ao abrir o app; até lá (e nos testes), os do motor.
static ICONS: OnceLock<IconSet> = OnceLock::new();

fn icons() -> &'static IconSet {
    ICONS.get_or_init(|| IconSet::new(&[], &[]).expect("os desenhos do motor são válidos"))
}

/// Troca os desenhos do motor pelos do app. Só vale antes do primeiro uso.
pub fn install(custom: &[IconArt], emotes: &[IconArt]) -> Result<(), String> {
    let _ = ICONS.set(IconSet::new(custom, emotes)?);
    Ok(())
}

/// Quantos emotes o app tem.
pub fn emotes() -> usize {
    icons().entries.len() - ALL.len()
}

/// Para os testes de cada app: os PNGs de `icons` e de `emotes` servem?
pub fn check_icons(custom: &[IconArt], emotes: &[IconArt]) -> Result<(), String> {
    IconSet::new(custom, emotes).map(|_| ())
}

/// Um desenho antes de ir para a textura.
struct Drawing {
    frames: Vec<RgbaImage>,
    scale: f32,
    fps: f32,
}

impl Drawing {
    fn load(art: &IconArt) -> Result<Self, String> {
        let strip = image::load_from_memory(art.png).map_err(|e| e.to_string())?.to_rgba8();
        let (width, h) = strip.dimensions();
        if !(1..=MAX_FRAMES).contains(&art.frames) {
            return Err(tf!(
                "tem {} quadros; pode ter de 1 a {MAX_FRAMES}",
                "has {} frames; it can have 1 to {MAX_FRAMES}",
                art.frames
            ));
        }
        if art.frames > 1 && !art.icon.can_move() {
            return Err(t!("não pode ser animado", "cannot be animated").into());
        }
        if !width.is_multiple_of(art.frames) {
            return Err(tf!(
                "a largura ({width} px) não se divide em {} quadros iguais",
                "the width ({width} px) does not split into {} equal frames",
                art.frames
            ));
        }
        let w = width / art.frames;
        if w > MAX_SIDE || h > MAX_SIDE {
            return Err(tf!(
                "o quadro tem {w}x{h} px; o máximo é {MAX_SIDE} px por lado",
                "the frame is {w}x{h} px; the limit is {MAX_SIDE} px per side"
            ));
        }
        for (name, value) in [("scale", art.scale), ("fps", art.fps)] {
            if !(value > 0.0 && value.is_finite()) {
                return Err(tf!("{name} precisa ser maior que 0", "{name} must be greater than 0"));
            }
        }
        let frames = (0..art.frames).map(|i| image::imageops::crop_imm(&strip, i * w, 0, w, h).to_image()).collect();
        Ok(Self { frames, scale: art.scale, fps: art.fps })
    }
}

impl IconSet {
    fn new(custom: &[IconArt], emotes: &[IconArt]) -> Result<Self, String> {
        let mut drawings: Vec<Drawing> =
            ALL.iter().map(|i| Drawing { frames: vec![i.drawing()], scale: ICON_SCALE, fps: 1.0 }).collect();
        for art in custom {
            let i = ALL
                .iter()
                .position(|&i| i == art.icon)
                .ok_or(t!("os emotes vão em `emotes`", "emotes go in `emotes`"))?;
            drawings[i] = Drawing::load(art).map_err(|why| format!("desenho {:?}: {why}", art.icon))?;
        }
        if emotes.len() > usize::from(u8::MAX) {
            return Err(t!("emotes demais", "too many emotes").into());
        }
        for (i, art) in emotes.iter().enumerate() {
            drawings.push(Drawing::load(art).map_err(|why| format!("emote {i}: {why}"))?);
        }

        // Em linhas, com um pixel vazio entre um quadro e outro.
        let (mut corners, mut width, mut height) = (Vec::new(), 0, 0);
        let (mut left, mut top) = (0, 0);
        for frame in drawings.iter().flat_map(|d| &d.frames) {
            let (w, h) = frame.dimensions();
            if left + w > SHEET_WIDTH {
                (left, top) = (0, height + 1);
            }
            corners.push([left, top]);
            left += w + 1;
            (width, height) = (width.max(left - 1), height.max(top + h));
        }

        let (mut sheet, mut corners) = (RgbaImage::new(width, height), corners.into_iter());
        let mut entries = Vec::new();
        for drawing in &drawings {
            let mut frames = Vec::new();
            for (frame, [left, top]) in drawing.frames.iter().zip(corners.by_ref()) {
                image::imageops::replace(&mut sheet, frame, left.into(), top.into());
                let [l, t, w, h] = [left, top, frame.width(), frame.height()].map(|c| c as f32);
                let (sw, sh) = (width as f32, height as f32);
                // O mesmo recuo dos quadros dos buddies, contra o pixel vizinho.
                let inset = 0.01;
                frames.push([(l + inset) / sw, (t + inset) / sh, (l + w - inset) / sw, (t + h - inset) / sh]);
            }
            let (w, h) = drawing.frames[0].dimensions();
            let size = [w, h].map(|c| c as f32 * drawing.scale / ICON_SCALE);
            entries.push(Entry { size, fps: drawing.fps, frames });
        }
        Ok(Self { sheet, entries })
    }

    fn entry(&self, icon: Icon) -> &Entry {
        let i = match icon {
            Icon::Emote(n) => ALL.len() + usize::from(n),
            _ => ALL.iter().position(|&i| i == icon).expect("todo desenho está na lista"),
        };
        // Um emote que o app não tem vira um "!".
        self.entries.get(i).unwrap_or(&self.entries[1])
    }
}

impl Entry {
    fn animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// Duração da animação, em segundos. Parado, zero.
    fn secs(&self) -> f32 {
        if self.animated() { self.frames.len() as f32 / self.fps } else { 0.0 }
    }

    /// O quadro depois de `age` segundos, parando no último.
    fn once(&self, age: f32) -> usize {
        ((age * self.fps) as usize).min(self.frames.len() - 1)
    }

    /// O mesmo, voltando ao começo.
    fn looped(&self, age: f32) -> usize {
        (age * self.fps) as usize % self.frames.len()
    }
}

impl Icon {
    fn art(self) -> &'static [&'static str] {
        match self {
            Icon::Heart => &[
                ".##...##.",
                "#hh#.#hh#",
                "#hvhhhhh#",
                "#hhhhhhh#",
                ".#hhhhh#.",
                "..#hhh#..",
                "...#h#...",
                "....#....",
            ],
            Icon::Alert => &[".ooo.", "oyyyo", "oyyyo", "oyyyo", "oyyyo", ".oyo.", ".ooo.", "oyyyo", "oyyyo", ".ooo."],
            Icon::Question => &[
                "..oooo..", ".obbbbo.", "obboobbo", "obo.obbo", ".o.obbo.", "..obbo..", "..obbo..", "..oooo..",
                "..obbo..", "..obbo..", "..oooo..",
            ],
            Icon::Zzz => &["ooooooo", "owwwwwo", "oooowoo", ".oowoo.", "oowoooo", "owwwwwo", "ooooooo"],
            Icon::Storm => &[
                "....oooo.....",
                "..oonnnnoo...",
                ".onnnnnnnnoo.",
                "onnnnnnnnnnno",
                "onnNnnnnNnnno",
                ".ooooyyooooo.",
                "....oyyo.....",
                "...oyyyyo....",
                "....ooyo.....",
                ".....oo......",
            ],
            Icon::Sweat => {
                &["...o...", "..obo..", "..obo..", ".obbbo.", "obwbbbo", "obwbbbo", "obbbbbo", ".obbbo.", "..ooo.."]
            }
            Icon::Ball => &[
                "...ooooo...",
                ".oorrrwwoo.",
                ".orrrrwwwo.",
                "orrvrrwwwwo",
                "orrrrrwwwwo",
                "orrrrrwwwwo",
                "owwwwwrrrro",
                "owwwwwrrrro",
                ".owwwwrrro.",
                ".oowwwrroo.",
                "...ooooo...",
            ],
            Icon::SantaHat => &[
                ".....oooo......",
                "...oorrrroo....",
                "..orrrrrrrro...",
                ".oorrrrrrrrro..",
                "owworrrrrrrro..",
                "owwoorrrrrrrro.",
                ".oo.orrrrrrrro.",
                "..owwwwwwwwwwwo",
                "..owwwwwwwwwwwo",
                "...ooooooooooo.",
            ],
            Icon::StrawHat => &[
                ".....ooooooo.....",
                "....osssssSso....",
                "....ossSsssso....",
                "....orrrrrrro....",
                "oooosssSsssssoooo",
                "osSsssssSssssSsso",
                ".oosssssssssssoo.",
                "...ooooooooooo...",
            ],
            Icon::Pumpkin => &[
                "......gg.....",
                ".....gg......",
                "..ooooooooo..",
                ".oppPpppPppo.",
                "oppyPpppPyppo",
                "opyyyPpPyyypo",
                "oppPppyppPppo",
                "opyyyyyyyyypo",
                ".opyPyyyPypo.",
                "..ooooooooo..",
            ],
            // Só do app; na altura de um "!".
            Icon::Emote(_) => Icon::Alert.art(),
        }
    }

    /// O desenho do motor.
    fn drawing(self) -> RgbaImage {
        let art = self.art();
        RgbaImage::from_fn(art[0].len() as u32, art.len() as u32, |x, y| {
            Rgba(color(art[y as usize].as_bytes()[x as usize]))
        })
    }

    /// Largura e altura, em pixels de desenho ([`ICON_SCALE`]).
    pub fn size(self) -> [f32; 2] {
        icons().entry(self).size
    }

    /// Quanto o desenho do app passa do tamanho do original, para cada lado:
    /// o que ele precisa se afastar para não cobrir o buddy.
    pub fn overhang(self) -> [f32; 2] {
        let (size, art) = (self.size(), self.art());
        [(size[0] - art[0].len() as f32).max(0.0) / 2.0, (size[1] - art.len() as f32).max(0.0) / 2.0]
    }

    /// Onde ele está na textura (ver [`Instance::uv`]). Animado, o primeiro
    /// quadro.
    pub fn uv(self) -> [f32; 4] {
        icons().entry(self).frames[0]
    }

    /// Só o que aparece em cima da cabeça pode ser animado: a bolinha já gira,
    /// e o chapéu acompanha os quadros do buddy.
    fn can_move(self) -> bool {
        !matches!(self, Icon::Ball | Icon::SantaHat | Icon::StrawHat | Icon::Pumpkin)
    }

    pub fn animated(self) -> bool {
        icons().entry(self).animated()
    }

    /// Quanto tempo ele fica na tela, tocando uma vez: `still` segundos, ou
    /// mais se a animação for mais longa.
    pub fn secs(self, still: f32) -> f32 {
        icons().entry(self).secs().max(still)
    }

    /// Tocando uma vez, há `age` segundos (ver [`Icon::at`]).
    pub fn once(self, age: f32, center: [f32; 2], pixel: f32, alpha: f32) -> Instance {
        let entry = icons().entry(self);
        Instance { uv: entry.frames[entry.once(age)], ..self.at(center, pixel, alpha) }
    }

    /// Repetindo, há `age` segundos (ver [`Icon::at`]).
    pub fn looped(self, age: f32, center: [f32; 2], pixel: f32, alpha: f32) -> Instance {
        let entry = icons().entry(self);
        Instance { uv: entry.frames[entry.looped(age)], ..self.at(center, pixel, alpha) }
    }

    /// Em pé, com o centro em `center` (tela) e `pixel` pixels da tela por
    /// pixel do desenho.
    pub fn at(self, center: [f32; 2], pixel: f32, alpha: f32) -> Instance {
        let size = self.size().map(|c| (c * pixel).round());
        let pos = std::array::from_fn(|i| (center[i] - size[i] * 0.5).round());
        Instance { pos, size, uv: self.uv(), turns: 0, flip: 0, angle: 0.0, alpha }
    }
}

fn color(c: u8) -> [u8; 4] {
    let [r, g, b] = match c {
        b'#' => [90, 20, 40],
        b'h' => [235, 60, 90],
        b'v' => [255, 205, 215],
        b'o' => [48, 34, 58],
        b'w' => [250, 250, 255],
        b'y' => [255, 214, 64],
        b'b' => [110, 200, 255],
        b'r' => [222, 56, 62],
        b's' => [240, 208, 120],
        b'S' => [205, 160, 80],
        b'p' => [245, 140, 40],
        b'P' => [208, 100, 28],
        b'n' => [142, 146, 176],
        b'N' => [104, 108, 142],
        b'g' => [70, 140, 70],
        _ => return [0; 4],
    };
    [r, g, b, 255]
}

/// A textura com todos os desenhos.
pub fn icon_sheet() -> RgbaImage {
    icons().sheet.clone()
}

/// O sheet em tons de ouro, com as mesmas luzes, sombras e transparência.
pub fn golden(sheet: &RgbaImage) -> RgbaImage {
    const RAMP: [(f32, [f32; 3]); 4] = [
        (0.0, [60.0, 30.0, 10.0]),
        (0.35, [178.0, 108.0, 20.0]),
        (0.7, [255.0, 208.0, 60.0]),
        (1.0, [255.0, 252.0, 215.0]),
    ];
    let mut out = sheet.clone();
    for Rgba([r, g, b, _]) in out.pixels_mut() {
        let light = (0.3 * f32::from(*r) + 0.59 * f32::from(*g) + 0.11 * f32::from(*b)) / 255.0;
        let i = RAMP[1..3].iter().filter(|(stop, _)| light >= *stop).count();
        let ((from, a), (to, z)) = (RAMP[i], RAMP[i + 1]);
        let t = (light - from) / (to - from);
        [*r, *g, *b] = std::array::from_fn(|c| (a[c] + (z[c] - a[c]) * t) as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_rectangle_and_uses_known_colors() {
        for icon in ALL {
            let art = icon.art();
            for line in art {
                assert_eq!(line.len(), art[0].len(), "{icon:?}: {line}");
                assert!(line.bytes().all(|c| c == b'.' || color(c)[3] > 0), "{icon:?}: {line}");
            }
        }
    }

    fn png(w: u32, h: u32) -> &'static [u8] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(w, h, Rgba([1, 2, 3, 255])).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner().leak()
    }

    /// Os pixels da textura que um quadro do desenho mostra.
    fn shown(set: &IconSet, icon: Icon, frame: usize) -> RgbaImage {
        let (w, h) = set.sheet.dimensions();
        let [l, t, r, b] = set.entry(icon).frames[frame];
        let [l, r] = [l, r].map(|c| (c * w as f32).round() as u32);
        let [t, b] = [t, b].map(|c| (c * h as f32).round() as u32);
        image::imageops::crop_imm(&set.sheet, l, t, r - l, b - t).to_image()
    }

    #[test]
    fn an_app_can_replace_some_icons_and_keep_the_others() {
        let set =
            IconSet::new(&[IconArt::new(Icon::Ball, png(40, 30), 1.5), IconArt::new(Icon::Heart, png(1, 1), 3.0)], &[])
                .unwrap();
        assert_eq!(set.entry(Icon::Ball).size, [20.0, 15.0]); // 40x30 a 1,5 = 60x45 na tela
        for icon in ALL {
            let expected = match icon {
                Icon::Ball => RgbaImage::from_pixel(40, 30, Rgba([1, 2, 3, 255])),
                Icon::Heart => RgbaImage::from_pixel(1, 1, Rgba([1, 2, 3, 255])),
                _ => icon.drawing(),
            };
            assert_eq!(shown(&set, icon, 0), expected, "{icon:?}");
        }
        assert!(ALL.iter().all(|i| i.overhang() == [0.0, 0.0])); // os do motor não mudam de lugar
    }

    /// `n` quadros de `w`x`h`, cada um de uma cor.
    fn strip(n: u32, w: u32, h: u32) -> &'static [u8] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        RgbaImage::from_fn(n * w, h, |x, _| Rgba([(x / w) as u8, 7, 7, 255]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner().leak()
    }

    #[test]
    fn animated_icons_keep_every_frame_even_when_they_fill_many_rows() {
        let moving = [Icon::Heart, Icon::Alert, Icon::Question, Icon::Zzz, Icon::Storm, Icon::Sweat];
        let png = strip(MAX_FRAMES, MAX_SIDE, MAX_SIDE);
        let set = IconSet::new(&moving.map(|i| IconArt::new(i, png, 1.0).animated(MAX_FRAMES, 10.0)), &[]).unwrap();
        // O pior caso ainda cabe numa textura do DX12 (8192 no wgpu).
        assert!(set.sheet.width() <= SHEET_WIDTH && set.sheet.height() <= 8192);
        for icon in moving {
            assert_eq!(set.entry(icon).size, [128.0 / 3.0; 2]);
            for frame in 0..MAX_FRAMES {
                let expected = RgbaImage::from_pixel(MAX_SIDE, MAX_SIDE, Rgba([frame as u8, 7, 7, 255]));
                assert!(shown(&set, icon, frame as usize) == expected, "{icon:?} {frame}");
            }
        }
        assert_eq!(shown(&set, Icon::Ball, 0), Icon::Ball.drawing());
    }

    #[test]
    fn animations_play_once_or_loop() {
        let set = IconSet::new(&[IconArt::new(Icon::Alert, strip(4, 5, 5), 3.0).animated(4, 2.0)], &[]).unwrap();
        let alert = set.entry(Icon::Alert);
        assert_eq!(alert.secs(), 2.0);
        let ages = [0.0, 0.49, 0.5, 1.9, 2.0, 2.6];
        assert_eq!(ages.map(|a| alert.once(a)), [0, 0, 1, 3, 3, 3]);
        assert_eq!(ages.map(|a| alert.looped(a)), [0, 0, 1, 3, 0, 1]);
        let still = set.entry(Icon::Heart);
        assert!(!still.animated() && still.secs() == 0.0 && still.once(9.0) == 0 && still.looped(9.0) == 0);
    }

    #[test]
    fn bad_icons_are_refused_with_their_name() {
        let art = |icon, png, scale| IconArt::new(icon, png, scale);
        for bad in [
            art(Icon::Heart, b"nada", 3.0),
            art(Icon::Heart, png(129, 1), 3.0),
            art(Icon::Heart, png(9, 9), 0.0),
            art(Icon::Heart, png(9, 9), 3.0).animated(2, 10.0), // 9 não se divide em 2
            art(Icon::Heart, png(258, 9), 3.0).animated(2, 10.0),
            art(Icon::Heart, png(9, 9), 3.0).animated(0, 10.0),
            art(Icon::Heart, png(65, 9), 3.0).animated(65, 10.0),
            art(Icon::Heart, png(9, 9), 3.0).animated(3, 0.0),
            art(Icon::Ball, png(9, 9), 3.0).animated(3, 10.0),
        ] {
            let error = check_icons(&[bad], &[]).unwrap_err();
            assert!(error.contains(&format!("{:?}", bad.icon)), "{error}");
        }
    }

    #[test]
    fn golden_keeps_the_transparency_and_the_order_of_the_tones() {
        let mut img = RgbaImage::new(3, 1);
        img.put_pixel(0, 0, Rgba([20, 20, 20, 255]));
        img.put_pixel(1, 0, Rgba([130, 130, 130, 90]));
        img.put_pixel(2, 0, Rgba([255, 255, 255, 0]));
        let gold = golden(&img);
        let px: Vec<_> = gold.pixels().collect();
        assert_eq!([px[0][3], px[1][3], px[2][3]], [255, 90, 0]);
        assert!(px[0][0] < px[1][0] && px[1][1] < px[2][1]);
        assert!(px[1][0] > px[1][2]); // cinza virou amarelado
    }
}
