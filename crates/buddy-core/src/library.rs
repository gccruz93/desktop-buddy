//! Gravação em `buddies/`: criar, atualizar e substituir as pastas dos buddies
//! (o editor e os pacotes). Nada fica pela metade: uma pasta nova é montada e
//! conferida ao lado de `buddies/` e só então entra lá.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{ImageFormat, ImageReader, Limits, RgbaImage};

use crate::config::{self, Act, ActArt, BuddyDef, MAX_SHEET_SIDE};
use crate::sound::{Sound, Wav};
use crate::system;

const SHEET: &str = "sheet.png";

/// Um buddy inteiro na memória, com os arquivos como eles são gravados.
#[derive(Debug, Clone)]
pub struct Bundle {
    pub def: BuddyDef,
    pub png: Vec<u8>,
    /// Os sons próprios; os do `buddy.json` que são `null` ficam só lá.
    pub sounds: BTreeMap<Sound, Vec<u8>>,
    /// As imagens dos `acts`.
    pub acts: BTreeMap<Act, Vec<u8>>,
}

impl Bundle {
    /// Lê o que o `buddy.json` cita, por `read` (nome do arquivo → conteúdo), e
    /// confere tudo. Os arquivos ganham nomes padrão: os citados podem não
    /// servir, ou apontar para fora da pasta.
    pub fn gather(
        mut def: BuddyDef,
        png: Vec<u8>,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        def.name = clean_name(&def.name).ok_or(t!("o buddy não tem nome", "the buddy has no name"))?;
        let sheet = decode_sheet(&png)?;
        config::validate(&def, sheet.width(), sheet.height())?;
        let mut sounds = BTreeMap::new();
        for (&sound, name) in &mut def.sounds {
            let Some(name) = name else { continue };
            let wav = read(name)?;
            Wav::parse(&wav).map_err(|e| format!("{name}: {e}"))?;
            sounds.insert(sound, wav);
            *name = sound_file(sound);
        }
        let mut acts = BTreeMap::new();
        for (&act, a) in &mut def.acts {
            let png = read(&a.sheet)?;
            let check = ActArt::new(a, png.clone().into()).and_then(|art| art.pixels());
            check.map_err(|e| format!("{}: {e}", a.sheet))?;
            acts.insert(act, png);
            a.sheet = act.file().into();
        }
        def.sheet = Some(SHEET.into());
        Ok(Self { def, png, sounds, acts })
    }

    /// De uma pasta de `buddies/`.
    pub fn from_folder(folder: &Path) -> Result<Self, String> {
        let def = read_def(folder)?;
        let read = |path: PathBuf| fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
        let png = read(config::sheet_path(folder, &def)?)?;
        Self::gather(def, png, |name| read(folder.join(name)))
    }

    /// Nome e conteúdo de cada arquivo da pasta.
    pub fn files(&self) -> Vec<(String, Vec<u8>)> {
        let mut files = vec![("buddy.json".into(), to_json(&self.def).into_bytes()), (SHEET.into(), self.png.clone())];
        files.extend(self.sounds.iter().map(|(&sound, wav)| (sound_file(sound), wav.clone())));
        files.extend(self.acts.iter().map(|(act, png)| (act.file().into(), png.clone())));
        files
    }
}

fn sound_file(sound: Sound) -> String {
    format!("{}.wav", format!("{sound:?}").to_lowercase())
}

pub fn read_def(folder: &Path) -> Result<BuddyDef, String> {
    let json = fs::read_to_string(folder.join("buddy.json")).map_err(|e| format!("buddy.json: {e}"))?;
    serde_json::from_str(&json).map_err(|e| format!("buddy.json: {e}"))
}

/// Abre o PNG sem confiar nele: o tamanho é conferido antes de reservar memória.
pub fn decode_sheet(png: &[u8]) -> Result<RgbaImage, String> {
    let mut reader = ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MAX_SHEET_SIDE), Some(MAX_SHEET_SIDE));
    reader.limits(limits);
    match reader.decode() {
        Ok(image) => Ok(image.to_rgba8()),
        Err(image::ImageError::Limits(_)) => Err(tf!(
            "a imagem é grande demais; o máximo é {MAX_SHEET_SIDE} px por lado",
            "the image is too large; the limit is {MAX_SHEET_SIDE} px per side"
        )),
        Err(e) => Err(tf!("a imagem não é um PNG que dê para ler ({e})", "the image is not a readable PNG ({e})")),
    }
}

/// O texto do `buddy.json`, sem o que está no padrão e com os inteiros sem `.0`.
pub fn to_json(def: &BuddyDef) -> String {
    let pretty = serde_json::to_string_pretty(def).expect("um buddy sempre vira JSON");
    let mut out = String::with_capacity(pretty.len());
    for line in pretty.lines() {
        // Um número está sempre no fim da linha dele; um texto termina em aspas.
        let (value, comma) = line.strip_suffix(',').map_or((line, ""), |value| (value, ","));
        out.extend([value.strip_suffix(".0").unwrap_or(value), comma, "\n"]);
    }
    out
}

/// Sem espaços sobrando nem caracteres de controle. `None` se não sobra nada.
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Nome de pasta para um buddy: "Pão de Queijo" vira `pao-de-queijo`.
pub fn slug(name: &str) -> String {
    let plain = |c: char| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c if c.is_alphanumeric() => c,
        _ => '-',
    };
    let mut slug = String::new();
    for c in name.to_lowercase().chars().map(plain).take(60) {
        if c != '-' || !(slug.is_empty() || slug.ends_with('-')) {
            slug.push(c);
        }
    }
    let slug = slug.trim_end_matches('-');
    // Nomes que o Windows guarda para ele (con, nul, com1...).
    let device = matches!(slug, "con" | "prn" | "aux" | "nul")
        || slug.strip_prefix("com").or(slug.strip_prefix("lpt")).is_some_and(|n| n.chars().count() == 1);
    if slug.is_empty() || device { format!("buddy-{slug}").trim_end_matches('-').into() } else { slug.into() }
}

/// Onde este buddy iria, se nenhum outro estiver no lugar.
pub fn home(base: &Path, name: &str) -> PathBuf {
    base.join("buddies").join(slug(name))
}

/// A primeira pasta livre: `blob`, `blob-2`, `blob-3`...
pub fn free_home(base: &Path, name: &str) -> PathBuf {
    let first = home(base, name);
    let next = (2..).map(|n| base.join("buddies").join(format!("{}-{n}", slug(name))));
    std::iter::once(first).chain(next).find(|p| !p.exists()).expect("sempre há um número livre")
}

fn denied(path: &Path, e: std::io::Error) -> String {
    tf!("Não foi possível gravar em {}: {e}", "Could not write to {}: {e}", path.display())
}

/// Grava uma pasta nova. Com `replace`, a que estiver no lugar vai para a
/// Lixeira; sem, é um erro haver uma.
pub fn create(base: &Path, folder: &Path, bundle: &Bundle, replace: bool) -> Result<(), String> {
    let buddies = base.join("buddies");
    fs::create_dir_all(&buddies).map_err(|e| denied(&buddies, e))?;
    let staging = base.join(format!(".novo-buddy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    let result = fill(&staging, bundle).and_then(|()| {
        if folder.exists() {
            if !replace {
                return Err(tf!("{} já existe", "{} already exists", folder.display()));
            }
            system::recycle(folder)?;
        }
        fs::rename(&staging, folder).map_err(|e| denied(folder, e))
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn fill(folder: &Path, bundle: &Bundle) -> Result<(), String> {
    fs::create_dir(folder).map_err(|e| denied(folder, e))?;
    for (name, bytes) in bundle.files() {
        fs::write(folder.join(&name), bytes).map_err(|e| denied(folder, e))?;
    }
    // Como o app vai ler.
    config::load_buddy(folder).map(|_| ())
}

/// Muda um buddy que já existe: o `buddy.json` e, se vier uma, a imagem. O
/// resto da pasta fica como está.
pub fn update(folder: &Path, def: &BuddyDef, png: Option<&[u8]>) -> Result<(), String> {
    if let Some(png) = png {
        write(&config::sheet_path(folder, def)?, png)?;
    }
    write(&folder.join("buddy.json"), to_json(def).as_bytes())
}

/// Troca o arquivo de uma vez: ou fica o antigo, ou o novo inteiro.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".novo");
    let staging = path.with_file_name(name);
    fs::write(&staging, bytes).and_then(|()| fs::rename(&staging, path)).map_err(|e| {
        let _ = fs::remove_file(&staging);
        denied(path, e)
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const JSON: &str = r#"{
        "name": "Pão", "sheet": "a/b.png", "speed": 50, "scale": 2.5, "steps": { "min": 2, "max": 5 },
        "sounds": { "pet": "oi.wav", "land": null },
        "frames": { "width": 4, "height": 4, "walk": { "row": 0, "count": 2, "fps": 10 } }
    }"#;

    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_pixel(width, height, image::Rgba([9, 9, 9, 255])).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    pub fn bundle() -> Bundle {
        let wav = crate::sound::tests::sample();
        Bundle::gather(serde_json::from_str(JSON).unwrap(), png(8, 4), |_| Ok(wav.clone())).unwrap()
    }

    /// Uma pasta só deste teste.
    pub fn temp(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("desktop-buddy-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn folder_names_are_safe() {
        for (name, folder) in [
            ("Pão de Queijo", "pao-de-queijo"),
            ("  ../..\\C:nul  ", "c-nul"),
            ("NUL", "buddy-nul"),
            ("com1", "buddy-com1"),
            ("Computador", "computador"),
            ("???", "buddy"),
            ("ポリン", "ポリン"),
        ] {
            assert_eq!(slug(name), folder, "{name}");
        }
    }

    #[test]
    fn the_json_is_short_and_reads_back() {
        let def = bundle().def;
        let json = to_json(&def);
        assert!(json.contains("\"speed\": 50,") && json.contains("\"scale\": 2.5,"), "{json}");
        assert!(!json.contains("climb") && !json.contains("hitbox") && !json.contains("start"), "{json}");
        let back: BuddyDef = serde_json::from_str(&json).unwrap();
        assert_eq!(format!("{back:?}"), format!("{def:?}"));
        // Um nome que parece número não é mexido.
        assert!(to_json(&BuddyDef { name: "v2.0".into(), ..def }).contains("\"v2.0\""));
    }

    #[test]
    fn creates_updates_and_never_overwrites() {
        let base = temp("library");
        let first = free_home(&base, "Pão");
        create(&base, &first, &bundle(), false).unwrap();
        assert!(create(&base, &first, &bundle(), false).is_err());
        assert_eq!(free_home(&base, "Pão"), base.join("buddies").join("pao-2"));

        let kind = config::load_buddy(&first).unwrap();
        assert_eq!((kind.def.name.as_str(), kind.sounds.len()), ("Pão", 2));
        let def = BuddyDef { speed: 80.0, ..kind.def };
        update(&first, &def, Some(&png(12, 4))).unwrap();
        let kind = config::load_buddy(&first).unwrap();
        assert_eq!((kind.def.speed, kind.sheet.width()), (80.0, 12));

        // Nada sobra pelo caminho.
        assert_eq!(fs::read_dir(&base).unwrap().count(), 1);
        assert_eq!(fs::read_dir(&first).unwrap().count(), 3);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn broken_images_are_refused() {
        assert!(decode_sheet(b"GIF89a").is_err());
        assert!(decode_sheet(&png(8, 4)[..40]).is_err());
        assert!(decode_sheet(&png(MAX_SHEET_SIDE + 1, 1)).unwrap_err().contains("grande demais"));
    }
}
