//! O buddy sendo editado, sem nada de janela: adivinhar os quadros de uma
//! imagem, conferir e gravar.

use std::fs;
use std::path::{Path, PathBuf};

use image::RgbaImage;

use crate::config::{self, Anchor, Animation, BuddyDef, Climb, Cursor, Facing, Frames, Head, Hitbox, Sleep, Steps};
use crate::library::{self, Bundle};
use crate::scene::clickable;

/// Altura na tela que um buddy novo procura ter, em pixels a 100%.
const USUAL_HEIGHT: f32 = 96.0;
/// Menor lado de quadro que faz sentido adivinhar.
const MIN_SIDE: u32 = 8;
/// Quanto de uma divisa pode ter desenho dos dois lados sem ser um corte.
const TOUCH: f32 = 0.1;
/// Como cada animação aparece no editor, e a velocidade de uma nova. Na ordem
/// de [`config::ANIM_NAMES`].
pub const ANIMS: [f32; 5] = [10.0, 4.0, 10.0, 6.0, 2.0];

/// O nome de uma das [`ANIMS`].
pub fn anim_name(i: usize) -> &'static str {
    match i {
        0 => t!("Andando", "Walking"),
        1 => t!("Parado", "Standing"),
        2 => t!("No ar", "In the air"),
        3 => t!("Na mão", "In your hand"),
        _ => t!("Dormindo", "Sleeping"),
    }
}
/// A ordem das linhas nos sheets dos buddies do app: parado, andando, no ar,
/// na mão e dormindo.
const USUAL_ROWS: [usize; 5] = [1, 0, 2, 3, 4];

pub struct Draft {
    pub def: BuddyDef,
    pub sheet: RgbaImage,
    png: Vec<u8>,
    /// Pasta do buddy; `None` = ainda não foi gravado.
    pub folder: Option<PathBuf>,
    /// A imagem não é a que está na pasta.
    new_sheet: bool,
    /// As animações foram marcadas à mão: não adivinhar de novo.
    pub marked: bool,
    /// As opcionais desligadas, para voltarem iguais.
    off: [Option<Animation>; 5],
    /// O `buddy.json` como está gravado.
    saved: String,
}

/// Quadros seguidos com algum desenho.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run {
    row: u32,
    start: u32,
    count: u32,
}

fn has_pixels(sheet: &RgbaImage, [w, h]: [u32; 2], col: u32, row: u32) -> bool {
    (row * h..(row + 1) * h).any(|y| (col * w..(col + 1) * w).any(|x| clickable(sheet.get_pixel(x, y))))
}

/// O primeiro grupo de quadros de cada linha que tem algum.
fn runs(sheet: &RgbaImage, frame: [u32; 2]) -> Vec<Run> {
    let (cols, rows) = (sheet.width() / frame[0], sheet.height() / frame[1]);
    (0..rows)
        .filter_map(|row| {
            let start = (0..cols).find(|&col| has_pixels(sheet, frame, col, row))?;
            let count = (start..cols).take_while(|&col| has_pixels(sheet, frame, col, row)).count() as u32;
            Some(Run { row, start, count })
        })
        .collect()
}

/// Lados possíveis para o quadro numa direção, do menor para o maior: os que
/// dividem a imagem sem cortar nenhum desenho. `joined[b]` = parte da divisa
/// `b` (0 a 1) com desenho dos dois lados; até `slack` não conta como corte.
fn sides(joined: &[f32], slack: f32) -> Vec<u32> {
    let len = joined.len() as u32;
    let clean = |s: &u32| len.is_multiple_of(*s) && (*s..len).step_by(*s as usize).all(|b| joined[b as usize] <= slack);
    (MIN_SIDE.min(len)..=len).filter(clean).collect()
}

/// Largura e altura do quadro, pelo desenho.
pub fn guess_frame(sheet: &RgbaImage) -> [u32; 2] {
    let (w, h) = sheet.dimensions();
    let solid = |x, y| clickable(sheet.get_pixel(x, y));
    let share = |count: usize, of: u32| count as f32 / of as f32;
    let columns: Vec<f32> =
        (0..w).map(|x| share((0..h).filter(|&y| x > 0 && solid(x - 1, y) && solid(x, y)).count(), h)).collect();
    let lines: Vec<f32> =
        (0..h).map(|y| share((0..w).filter(|&x| y > 0 && solid(x, y - 1) && solid(x, y)).count(), w)).collect();
    // Num sheet de verdade, as linhas começam na primeira coluna, sem buracos.
    let tidy = |frame: &[u32; 2]| {
        (0..h / frame[1]).all(|row| {
            let mut filled = (0..w / frame[0]).map(|col| has_pixels(sheet, *frame, col, row));
            filled.next() == Some(true) && !filled.skip_while(|&f| f).any(|f| f)
        })
    };
    let smallest = |slack: f32| {
        let (widths, heights) = (sides(&columns, slack), sides(&lines, slack));
        let mut sizes: Vec<[u32; 2]> = widths.iter().flat_map(|&w| heights.iter().map(move |&h| [w, h])).collect();
        sizes.sort_by_key(|[w, h]| w * h);
        sizes.into_iter().find(tidy)
    };
    match smallest(0.0) {
        Some(size) if size[0] < w && size[1] < h => size,
        // Uma linha ou coluna só, ou quadros que se encostam um pouco (a antena
        // de um no pé do outro).
        _ => match smallest(TOUCH) {
            Some(size) if size != [w, h] => size,
            // Encostam de lado a lado: uma tira costuma ter quadros quadrados.
            _ if w > h && w.is_multiple_of(h) => [h, h],
            _ => [w, h],
        },
    }
}

/// As animações pelas linhas do sheet, na ordem dos buddies do app. Uma linha
/// só é `walk`.
fn guess_anims(sheet: &RgbaImage, frame: [u32; 2]) -> [Option<Animation>; 5] {
    let mut anims = [None; 5];
    let runs = runs(sheet, frame);
    let order = if runs.len() == 1 { &[0][..] } else { &USUAL_ROWS[..] };
    for (run, &i) in runs.iter().zip(order) {
        anims[i] =
            Some(Animation { row: run.row, start: run.start, count: run.count, fps: ANIMS[i], ..Default::default() });
    }
    anims
}

/// Ampliação que deixa o buddy com o tamanho dos outros, sem borrar.
fn usual_scale(height: u32) -> f32 {
    let scale = USUAL_HEIGHT / height as f32;
    if scale >= 1.0 { scale.round().min(8.0) } else { ((scale * 10.0).round() / 10.0).max(0.1) }
}

impl Draft {
    /// Um buddy novo com a imagem deste arquivo.
    pub fn from_image(path: &Path) -> Result<Self, String> {
        let (png, sheet) = read_image(path)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        // "sheet" não é nome de ninguém.
        let name = if stem.eq_ignore_ascii_case("sheet") { String::new() } else { stem.replace(['_', '-'], " ") };
        let walk = Animation { count: 1, fps: ANIMS[0], ..Default::default() };
        let def = BuddyDef {
            name: library::clean_name(&name).unwrap_or_default(),
            sheet: None,
            anchor: Anchor::Bottom,
            padding: 0.0,
            speed: 80.0,
            steps: Steps { min: 2, max: 6 },
            scale: 1.0,
            sleep: Sleep::default(),
            hitbox: None,
            cursor: Cursor::default(),
            climb: Climb::default(),
            social: true,
            feet: None,
            head: None,
            sounds: Default::default(),
            frames: Frames {
                width: 1,
                height: 1,
                facing: Facing::Right,
                walk,
                idle: None,
                fall: None,
                drag: None,
                sleep: None,
                rooted: false,
            },
            acts: Default::default(),
            catch: 0.5,
            info: Vec::new(),
            en: None,
        };
        let mut draft = Self {
            def,
            sheet,
            png,
            folder: None,
            new_sheet: true,
            marked: false,
            off: [None; 5],
            saved: String::new(),
        };
        draft.detect();
        draft.def.scale = usual_scale(draft.def.frames.height);
        Ok(draft)
    }

    /// O buddy desta pasta de `buddies/`.
    pub fn from_folder(folder: &Path) -> Result<Self, String> {
        let def = library::read_def(folder)?;
        let (png, sheet) = read_image(&config::sheet_path(folder, &def)?)?;
        Ok(Self {
            saved: library::to_json(&def),
            def,
            sheet,
            png,
            folder: Some(folder.to_path_buf()),
            new_sheet: false,
            marked: true,
            off: [None; 5],
        })
    }

    /// Troca a imagem. As animações continuam se ainda couberem nela.
    pub fn set_image(&mut self, path: &Path) -> Result<(), String> {
        (self.png, self.sheet) = read_image(path)?;
        self.new_sheet = true;
        if !self.marked || self.anim_problem().is_some() {
            self.detect();
        }
        Ok(())
    }

    /// Adivinha o tamanho do quadro e as animações.
    pub fn detect(&mut self) {
        self.set_frame(guess_frame(&self.sheet));
        self.guess_anims();
    }

    /// Muda o tamanho do quadro e, se elas não foram marcadas à mão, as animações.
    pub fn resize(&mut self, frame: [u32; 2]) {
        self.set_frame(frame);
        if !self.marked {
            self.guess_anims();
        }
    }

    fn set_frame(&mut self, [w, h]: [u32; 2]) {
        let f = &mut self.def.frames;
        (f.width, f.height) = (w.clamp(1, self.sheet.width()), h.clamp(1, self.sheet.height()));
        // Fora do quadro novo, eles não serviriam mais.
        let (w, h) = (f.width as f32, f.height as f32);
        self.def.feet = self.def.feet.filter(|p| p.x <= w && p.y <= h);
        self.def.head = self.def.head.filter(|p| p.x <= w && p.y.is_none_or(|y| y <= h));
        self.def.hitbox = self.def.hitbox.filter(|b| b.x < w && b.y < h && b.x + b.width > 0.0 && b.y + b.height > 0.0);
    }

    fn guess_anims(&mut self) {
        let mut anims = guess_anims(&self.sheet, self.frame());
        // Imagem vazia, ou uma animação que não está nas linhas de costume.
        anims[0] = anims[0].or(Some(Animation { count: 1, fps: ANIMS[0], ..Default::default() }));
        for (i, anim) in anims.into_iter().enumerate() {
            self.put(i, anim);
        }
        (self.off, self.marked) = ([None; 5], false);
    }

    pub fn frame(&self) -> [u32; 2] {
        [self.def.frames.width, self.def.frames.height]
    }

    /// Colunas e linhas de quadros na imagem.
    pub fn grid(&self) -> [u32; 2] {
        let [w, h] = self.frame();
        [self.sheet.width() / w, self.sheet.height() / h]
    }

    pub fn anim(&self, i: usize) -> Option<Animation> {
        self.def.frames.anims()[i]
    }

    /// A animação `i`, ou o que aparece no lugar dela: o texto e a animação,
    /// já na velocidade que o app usa.
    pub fn shown(&self, i: usize) -> Animation {
        let still = |a: Option<Animation>| a.unwrap_or(Animation { count: 1, ..self.def.frames.walk });
        let f = &self.def.frames;
        match (self.anim(i), i) {
            (Some(anim), _) => anim,
            (None, 1) => still(None),
            (None, 4) => {
                let idle = still(f.idle);
                Animation { fps: idle.fps * crate::buddy::SLEEP_FALLBACK_RATE, ..idle }
            }
            _ => f.walk,
        }
    }

    fn put(&mut self, i: usize, anim: Option<Animation>) {
        let f = &mut self.def.frames;
        match i {
            0 => (f.walk, f.rooted) = (anim.unwrap_or(f.walk), false),
            1 => {
                f.idle = anim;
                // Quem não anda só tem esta: sem ela, a mesma vira a de andar.
                f.rooted &= anim.is_some();
                f.walk = anim.filter(|_| f.rooted).unwrap_or(f.walk);
            }
            2 => f.fall = anim,
            3 => f.drag = anim,
            _ => f.sleep = anim,
        }
    }

    pub fn set_anim(&mut self, i: usize, mut anim: Animation) {
        // Com menos quadros, o do som pode ter saído.
        anim.sound_frame = anim.sound_frame.min(anim.count.saturating_sub(1));
        self.put(i, Some(anim));
        self.marked = true;
    }

    /// Liga ou desliga uma das opcionais.
    pub fn toggle_anim(&mut self, i: usize) {
        match self.anim(i) {
            Some(anim) if i > 0 => {
                self.off[i] = Some(anim);
                self.put(i, None);
            }
            Some(_) => return,
            None => {
                let anim = self.off[i].unwrap_or_else(|| self.free_anim(i));
                self.put(i, Some(anim));
            }
        }
        self.marked = true;
    }

    /// A primeira linha que nenhuma animação usa, ou a de `walk`.
    fn free_anim(&self, i: usize) -> Animation {
        let used: Vec<u32> = self.def.frames.anims().into_iter().flatten().map(|a| a.row).collect();
        let free = runs(&self.sheet, self.frame()).into_iter().find(|r| !used.contains(&r.row));
        let fps = ANIMS[i];
        free.map_or(Animation { fps, sound_frame: 0, ..self.def.frames.walk }, |r| Animation {
            row: r.row,
            start: r.start,
            count: r.count,
            fps,
            ..Default::default()
        })
    }

    /// Marca os quadros de `from` a `to` (coluna e linha); vale a linha do primeiro.
    pub fn mark(&mut self, i: usize, from: [u32; 2], to: u32) {
        let before = self.anim(i).or(self.off[i]);
        let before = before.unwrap_or(Animation { fps: ANIMS[i], ..Default::default() });
        let (start, end) = (from[0].min(to), from[0].max(to));
        self.set_anim(i, Animation { row: from[1], start, count: end - start + 1, ..before });
    }

    /// A cabeça como o app a vê no quadro `cell` (coluna e linha), sem contar o
    /// ponto próprio de uma animação.
    pub fn head(&self, [col, row]: [u32; 2]) -> [f32; 2] {
        let ([w, h], [cols, rows]) = (self.frame(), self.grid());
        let Head { x, y } = self.def.head.unwrap_or(Head { x: w as f32 / 2.0, y: None });
        let found = || {
            let inside = col < cols && row < rows;
            if inside { crate::decor::head_top(&self.sheet, [w, h], [col * w, row * h], x) } else { 0.0 }
        };
        [x, y.unwrap_or_else(found)]
    }

    /// Quem usa o quadro desta célula; `prefer` ganha se for uma delas.
    pub fn anim_at(&self, [col, row]: [u32; 2], prefer: usize) -> Option<usize> {
        let uses = |i: &usize| {
            self.anim(*i).is_some_and(|a| a.row == row && (a.start..a.start.saturating_add(a.count)).contains(&col))
        };
        std::iter::once(prefer).chain(0..ANIMS.len()).find(uses)
    }

    /// A menor pílula em volta do desenho de todos os quadros usados.
    pub fn snug_hitbox(&self) -> Hitbox {
        let ([w, h], [cols, rows]) = (self.frame(), self.grid());
        let mut found: Option<[u32; 4]> = None;
        for a in self.def.frames.anims().into_iter().flatten().filter(|a| a.row < rows) {
            for col in a.start..a.start.saturating_add(a.count).min(cols) {
                for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                    if clickable(self.sheet.get_pixel(col * w + x, a.row * h + y)) {
                        let [l, t, r, b] = found.unwrap_or([x, y, x, y]);
                        found = Some([l.min(x), t.min(y), r.max(x), b.max(y)]);
                    }
                }
            }
        }
        let [l, t, r, b] = found.unwrap_or([0, 0, w - 1, h - 1]).map(|v| v as f32);
        Hitbox { x: l, y: t, width: r - l + 1.0, height: b - t + 1.0 }
    }

    fn anim_problem(&self) -> Option<String> {
        let [cols, rows] = self.grid();
        (0..ANIMS.len()).find_map(|i| {
            let a = self.anim(i)?;
            let fits = a.row < rows && a.start.saturating_add(a.count) <= cols;
            (!fits).then(|| tf!("\"{}\" passa do fim da imagem", "\"{}\" goes past the end of the image", anim_name(i)))
        })
    }

    /// Por que ainda não dá para gravar.
    pub fn problem(&self) -> Option<String> {
        if library::clean_name(&self.def.name).is_none() {
            return Some(t!("Dê um nome ao buddy", "Give the buddy a name").into());
        }
        let valid = || config::validate(&self.def, self.sheet.width(), self.sheet.height()).err();
        self.anim_problem().or_else(valid)
    }

    pub fn changed(&self) -> bool {
        self.new_sheet || library::to_json(&self.def) != self.saved
    }

    /// Grava em `buddies/`: na pasta de onde veio, ou numa nova.
    pub fn save(&mut self, base: &Path) -> Result<PathBuf, String> {
        if let Some(problem) = self.problem() {
            return Err(problem);
        }
        self.def.name = library::clean_name(&self.def.name).unwrap_or_default();
        let folder = match &self.folder {
            Some(folder) => {
                library::update(folder, &self.def, self.new_sheet.then_some(&self.png[..]))?;
                folder.clone()
            }
            None => {
                let bundle = Bundle::gather(self.def.clone(), self.png.clone(), |name| Err(name.into()))?;
                let folder = library::free_home(base, &self.def.name);
                library::create(base, &folder, &bundle, false)?;
                self.def = bundle.def;
                folder
            }
        };
        self.saved = library::to_json(&self.def);
        (self.new_sheet, self.folder) = (false, Some(folder.clone()));
        Ok(folder)
    }
}

fn read_image(path: &Path) -> Result<(Vec<u8>, RgbaImage), String> {
    let png =
        fs::read(path).map_err(|e| tf!("Não foi possível abrir {}: {e}", "Could not open {}: {e}", path.display()))?;
    let sheet = library::decode_sheet(&png)?;
    Ok((png, sheet))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::library::tests::temp;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Os sheets do app são adivinhados como o `buddy.json` deles diz.
    #[test]
    fn the_bundled_sheets_are_detected() {
        for name in ["blob", "nina", "pino", "tito"] {
            let folder = repo().join("buddies").join(name);
            let real = Draft::from_folder(&folder).unwrap();
            let guess = Draft::from_image(&folder.join("sheet.png")).unwrap();
            assert_eq!(guess.frame(), real.frame(), "{name}");
            let cells = |d: &Draft| d.def.frames.anims().map(|a| a.map(|a| (a.row, a.start, a.count)));
            assert_eq!(cells(&guess), cells(&real), "{name}");
            assert_eq!((guess.def.scale, guess.def.name.as_str()), (3.0, ""), "{name}");
            assert!(!real.changed() && guess.changed());
        }
    }

    fn sheet(cols: u32, rows: u32, frame: [u32; 2], margin: u32) -> RgbaImage {
        let [w, h] = frame;
        RgbaImage::from_fn(cols * w, rows * h, |x, y| {
            let inside = |v: u32, side: u32| (margin..side - margin).contains(&(v % side));
            image::Rgba([9, 9, 9, if inside(x, w) && inside(y, h) { 255 } else { 0 }])
        })
    }

    #[test]
    fn detects_other_shapes() {
        assert_eq!(guess_frame(&sheet(3, 2, [24, 40], 2)), [24, 40]);
        // Tira de quadros que encostam uns nos outros.
        assert_eq!(guess_frame(&sheet(4, 1, [32, 32], 0)), [32, 32]);
        // Um desenho só, e uma imagem vazia.
        assert_eq!(guess_frame(&sheet(1, 1, [50, 70], 3)), [50, 70]);
        assert_eq!(guess_frame(&RgbaImage::new(50, 70)), [50, 70]);
        assert_eq!(guess_frame(&RgbaImage::new(3, 3)), [3, 3]);
    }

    #[test]
    fn a_buddy_goes_from_image_to_folder_and_back() {
        let base = temp("draft");
        let image = base.join("meu_bicho.png");
        sheet(4, 2, [16, 16], 2).save(&image).unwrap();
        let mut draft = Draft::from_image(&image).unwrap();
        assert_eq!((draft.def.name.as_str(), draft.def.scale), ("meu bicho", 6.0));
        // Sem as opcionais: valem as substitutas.
        assert!(draft.anim(1).is_some() && draft.anim(2).is_none());
        assert_eq!(draft.shown(2), draft.def.frames.walk);

        draft.mark(4, [3, 0], 1);
        assert_eq!(draft.anim(4), Some(Animation { start: 1, count: 3, fps: 2.0, ..Default::default() }));
        draft.toggle_anim(4);
        assert_eq!(draft.anim(4), None);
        draft.toggle_anim(4);
        assert_eq!(draft.anim(4).unwrap().count, 3);
        draft.toggle_anim(0); // andar é obrigatório
        assert!(draft.anim(0).is_some());
        draft.def.hitbox = Some(draft.snug_hitbox());
        assert_eq!(draft.def.hitbox, Some(Hitbox { x: 2.0, y: 2.0, width: 12.0, height: 12.0 }));

        let folder = draft.save(&base).unwrap();
        assert_eq!(folder, base.join("buddies").join("meu-bicho"));
        assert!(!draft.changed());
        let mut again = Draft::from_folder(&folder).unwrap();
        assert!(!again.changed());
        assert_eq!(library::to_json(&again.def), library::to_json(&draft.def));
        again.def.speed = 200.0;
        assert!(again.changed());
        assert_eq!(again.save(&base).unwrap(), folder);
        assert_eq!(Draft::from_folder(&folder).unwrap().def.speed, 200.0);

        // Outro com o mesmo nome não apaga o primeiro.
        let mut other = Draft::from_image(&image).unwrap();
        assert_eq!(other.save(&base).unwrap(), base.join("buddies").join("meu-bicho-2"));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn problems_are_told_before_saving() {
        let base = temp("draft-problems");
        let image = base.join("sheet.png");
        sheet(4, 2, [16, 16], 2).save(&image).unwrap();
        let mut draft = Draft::from_image(&image).unwrap();
        assert!(draft.problem().unwrap().contains("nome") && draft.save(&base).is_err());
        draft.def.name = "Bicho".into();
        assert_eq!(draft.problem(), None);
        draft.def.frames.walk.count = 9;
        assert!(draft.problem().unwrap().contains("Andando"));
        // Marcadas à mão, continuam ao mudar o quadro; sem marcar, são refeitas.
        draft.detect();
        draft.resize([32, 32]);
        assert_eq!((draft.grid(), draft.anim(0).unwrap().count), ([2, 1], 2));
        assert_eq!(draft.problem(), None);
        // Com outra imagem em que elas não cabem, começa de novo.
        draft.mark(0, [1, 0], 1);
        sheet(1, 1, [20, 20], 2).save(&image).unwrap();
        draft.set_image(&image).unwrap();
        assert_eq!((draft.frame(), draft.problem()), ([20, 20], None));
        fs::remove_dir_all(&base).unwrap();
    }
}
