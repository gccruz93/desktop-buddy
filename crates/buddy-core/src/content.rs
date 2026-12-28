//! De onde vêm a configuração e os buddies: uma pasta que o usuário edita, ou
//! embutidos no executável.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use crate::config::{self, AppConfig, BuddyKind};
use crate::lang;
use crate::maps::{self, Map};
use crate::music::Song;
use crate::sayings::Sayings;
use crate::sound::SoundClip;

/// Um buddy dentro do executável.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedBuddy {
    /// O texto do `buddy.json`; os campos `sheet` e `sounds` dele não são
    /// usados.
    pub json: &'static str,
    /// O PNG do sprite sheet.
    pub sheet: &'static [u8],
    /// Os sons só dele; os que faltarem são os do app.
    pub sounds: &'static [SoundClip],
    /// Os PNGs dos `acts`, pelo nome que está no `sheet` de cada um.
    pub images: &'static [(&'static str, &'static [u8])],
}

#[derive(Debug, Clone)]
pub enum Content {
    /// Pasta com `buddies/` e, opcionais, `config.json`, `maps.json` e `music/` (ver
    /// [`base_dir`](crate::base_dir)). As configurações mostram *Recarregar* e *Abrir pasta*.
    Folder(PathBuf),
    /// Tudo no executável: o usuário só muda o que está nas configurações.
    Embedded {
        /// O texto do `config.json`; `"{}"` = tudo no padrão.
        config: &'static str,
        buddies: &'static [EmbeddedBuddy],
        /// O texto do `maps.json`; `"[]"` = nenhum mapa.
        maps: &'static str,
        /// As músicas dos mapas: o nome usado em `music` e o MP3.
        music: &'static [(&'static str, &'static [u8])],
        /// O que os buddies dizem de vez em quando.
        sayings: Sayings,
    },
}

/// O que [`Content::inspect`] viu num buddy.
#[derive(Debug, Clone, PartialEq)]
pub struct BuddyReport {
    pub name: String,
    /// Animações opcionais que ele não tem.
    pub missing: Vec<&'static str>,
    /// Quadros sem nenhum pixel visível, como `walk 3`.
    pub empty_frames: Vec<String>,
}

impl Content {
    /// A pasta do usuário, se há uma.
    pub(crate) fn folder(&self) -> Option<&Path> {
        match self {
            Self::Folder(base) => Some(base),
            Self::Embedded { .. } => None,
        }
    }

    pub(crate) fn config(&self) -> Result<AppConfig, String> {
        match self {
            Self::Folder(base) => config::load_app_config(base),
            Self::Embedded { config, .. } => {
                config::parse_app_config(config, t!("configuração embutida", "built-in configuration"))
            }
        }
    }

    /// Os buddies que servem, e os motivos dos que ficaram de fora.
    pub(crate) fn buddies(&self) -> (Vec<BuddyKind>, Vec<String>) {
        match self {
            Self::Folder(base) => config::load_buddies(base),
            Self::Embedded { buddies, .. } => {
                let (mut kinds, mut errors) = (Vec::new(), Vec::new());
                for (i, b) in buddies.iter().enumerate() {
                    match config::parse_buddy(b.json, b.sheet, b.sounds, b.images) {
                        Ok(kind) => kinds.push(kind),
                        Err(e) => errors.push(tf!("buddy embutido {i}: {e}", "built-in buddy {i}: {e}")),
                    }
                }
                (kinds, errors)
            }
        }
    }

    /// Os mapas que servem, e o que há de errado nos outros.
    pub(crate) fn maps(&self, kinds: &[BuddyKind]) -> (Vec<Map>, Vec<String>) {
        match self {
            Self::Folder(base) => {
                let path = base.join("maps.json");
                if !path.exists() {
                    return Default::default(); // arquivo opcional
                }
                match std::fs::read_to_string(&path) {
                    Ok(text) => maps::load(&text, kinds, |name| {
                        let path = base.join("music").join(name);
                        path.is_file().then_some(Song::File(path))
                    }),
                    Err(e) => (Vec::new(), vec![format!("{}: {e}", path.display())]),
                }
            }
            Self::Embedded { maps, music, .. } => maps::load(maps, kinds, |name| {
                music.iter().find(|(n, _)| *n == name).map(|&(name, mp3)| Song::Embedded { name, mp3 })
            }),
        }
    }

    /// O que os buddies dizem no idioma de agora, uma frase por linha: `falas.txt`
    /// e `falas.en.txt`, na pasta do usuário.
    pub(crate) fn sayings(&self) -> Cow<'static, str> {
        match self {
            Self::Folder(base) => {
                let file = if lang::english() { "falas.en.txt" } else { "falas.txt" };
                // Opcional: sem o arquivo ninguém fala.
                std::fs::read_to_string(base.join(file)).unwrap_or_default().into()
            }
            Self::Embedded { sayings, .. } => if lang::english() { sayings.en } else { sayings.pt }.into(),
        }
    }

    pub(crate) fn empty_message(&self) -> String {
        match self {
            Self::Folder(base) => {
                tf!("Nenhum buddy encontrado em {}", "No buddies found in {}", base.join("buddies").display())
            }
            Self::Embedded { .. } => t!("Nenhum buddy embutido", "No built-in buddies").to_string(),
        }
    }

    /// Releitura com o app aberto. Erro (e o app continua como está) só se a
    /// configuração não serve ou não sobra nenhum buddy; com alguns quebrados,
    /// vêm os outros e a lista de motivos.
    pub(crate) fn reload(&self) -> Result<(AppConfig, Vec<BuddyKind>, Vec<String>), String> {
        let config = self.config()?;
        let (kinds, errors) = self.buddies();
        if !kinds.is_empty() {
            return Ok((config, kinds, errors));
        }
        Err(if errors.is_empty() { self.empty_message() } else { errors.join("\n\n") })
    }

    /// Para os testes de cada app: carrega tudo sem abrir nada. Erro se a
    /// configuração, algum buddy ou algum mapa não serve.
    pub fn inspect(&self) -> Result<Vec<BuddyReport>, Vec<String>> {
        self.config().map_err(|e| vec![e])?;
        let (kinds, mut errors) = self.buddies();
        let (maps, problems) = self.maps(&kinds);
        errors.extend(problems);
        let song = |m: &Map| m.music.as_ref()?.check().err().map(|e| format!("{}: {e}", m.name));
        errors.extend(maps.iter().filter_map(song));
        for kind in &kinds {
            let broken = kind.acts.iter().filter_map(|(act, art)| Some((act, art.pixels().err()?)));
            errors.extend(broken.map(|(act, e)| format!("{}: acts.{act:?}: {e}", kind.def.name)));
        }
        if errors.is_empty() { Ok(kinds.iter().map(report).collect()) } else { Err(errors) }
    }
}

fn report(kind: &BuddyKind) -> BuddyReport {
    let f = &kind.def.frames;
    let (mut missing, mut empty_frames) = (Vec::new(), Vec::new());
    for (name, anim) in config::ANIM_NAMES.into_iter().zip(f.anims()) {
        let Some(anim) = anim else {
            missing.push(name);
            continue;
        };
        for i in 0..anim.count {
            let (x, y) = ((anim.start + i) * f.width, anim.row * f.height);
            let visible =
                (0..f.width * f.height).any(|p| kind.sheet.get_pixel(x + p % f.width, y + p / f.width)[3] > 0);
            if !visible {
                empty_frames.push(format!("{name} {i}"));
            }
        }
    }
    BuddyReport { name: kind.def.name.clone(), missing, empty_frames }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const JSON: &str = r#"{ "name": "Teste", "speed": 50, "steps": { "min": 2, "max": 5 },
        "frames": { "width": 32, "height": 32, "walk": { "row": 0, "count": 2, "fps": 10 } } }"#;

    /// Um PNG de 64x32 com só o primeiro quadro pintado.
    fn png() -> &'static [u8] {
        let sheet = image::RgbaImage::from_fn(64, 32, |x, _| image::Rgba([9, 9, 9, if x < 32 { 255 } else { 0 }]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        sheet.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner().leak()
    }

    fn embedded(config: &'static str, buddies: Vec<EmbeddedBuddy>) -> Content {
        Content::Embedded { config, buddies: buddies.leak(), maps: "[]", music: &[], sayings: Sayings::NONE }
    }

    #[test]
    fn embedded_buddies_load_without_any_file() {
        let good = EmbeddedBuddy { json: JSON, sheet: png(), sounds: &[], images: &[] };
        let content = embedded(r#"{ "max_buddies": 7 }"#, vec![good]);
        assert_eq!(content.config().unwrap().max_buddies, 7);
        assert!(content.folder().is_none());
        let report = content.inspect().unwrap().remove(0);
        assert_eq!((report.name.as_str(), report.empty_frames), ("Teste", vec!["walk 1".to_string()]));
        assert_eq!(report.missing, ["idle", "fall", "drag", "sleep"]);

        let broken = EmbeddedBuddy { sheet: b"nada", ..good };
        let (kinds, errors) = embedded("{}", vec![broken, good]).buddies();
        assert_eq!((kinds.len(), errors.len()), (1, 1));
        assert!(embedded("{}", vec![broken, good]).inspect().is_err());
        assert!(embedded(r#"{ "max_fps": 0 }"#, vec![good]).inspect().is_err());
        assert!(embedded("{}", vec![]).reload().is_err());

        let maps = r#"[{ "name": "M", "max": 1, "respawn": { "min": 1, "max": 1 }, "mobs": [{ "mob": "teste" }] }]"#;
        let sayings = Sayings::NONE;
        let with = |maps, music| Content::Embedded { config: "{}", buddies: vec![good].leak(), maps, music, sayings };
        assert!(with(maps, &[]).inspect().is_ok());
        assert!(with("[{}]", &[]).inspect().is_err());
        let song = maps.replacen("\"max\"", "\"music\": \"m.mp3\", \"max\"", 1).leak();
        assert!(with(song, &[]).inspect().is_err());
        assert!(with(song, &[("m.mp3", b"nada")]).inspect().is_err());
        assert!(with(song, vec![("m.mp3", crate::music::tests::silence(10))].leak()).inspect().is_ok());
    }

    #[test]
    fn reload_skips_broken_buddies_but_needs_a_config_and_one_buddy() {
        let root = std::env::temp_dir().join(format!("desktop-buddy-reload-{}", std::process::id()));
        let content = Content::Folder(root.clone());
        let buddy = root.join("buddies/a");
        fs::create_dir_all(&buddy).unwrap();
        assert!(content.reload().is_err()); // pasta sem buddy.json
        fs::write(buddy.join("buddy.json"), JSON).unwrap();
        fs::write(buddy.join("sheet.png"), png()).unwrap();
        assert_eq!(content.reload().map(|(_, k, e)| (k.len(), e.len())), Ok((1, 0)));
        fs::write(root.join("config.json"), "{ errado").unwrap();
        assert!(content.reload().is_err());
        fs::remove_file(root.join("config.json")).unwrap();
        fs::create_dir_all(root.join("buddies/quebrado")).unwrap();
        let (_, kinds, errors) = content.reload().unwrap();
        assert_eq!(kinds.len(), 1);
        assert!(errors.len() == 1 && errors[0].contains("quebrado"));
        fs::remove_dir_all(&root).unwrap();
        assert!(content.reload().is_err()); // nem a pasta buddies/
    }
}
