//! Pacotes da comunidade: um `.zip` com um ou mais buddies, cada um numa pasta
//! com o seu `buddy.json` (ou um só, solto na raiz).
//!
//! O arquivo vem de outra pessoa: nada dele é extraído direto para o disco. Só
//! o que cada `buddy.json` cita é lido, com limite de tamanho, conferido, e
//! gravado com nomes nossos ([`Bundle`]).

use std::fs::File;
use std::io::{Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::BuddyDef;
use crate::library::{self, Bundle};

const MAX_BUDDIES: usize = 50;
const MAX_ENTRIES: usize = 5_000;
/// Tamanho máximo de um arquivo, e de tudo o que se lê do pacote.
const MAX_FILE: u64 = 32 << 20;
const MAX_TOTAL: u64 = 128 << 20;

/// O pacote aberto e o que já foi lido dele.
struct Source<R> {
    zip: ZipArchive<R>,
    /// Caminhos com `/`, na ordem do arquivo.
    names: Vec<String>,
    read: u64,
}

impl<R: Read + Seek> Source<R> {
    fn open(reader: R) -> Result<Self, String> {
        let mut zip = ZipArchive::new(reader)
            .map_err(|e| tf!("não é um .zip que dê para abrir ({e})", "not a .zip that can be opened ({e})"))?;
        if zip.len() > MAX_ENTRIES {
            return Err(t!("arquivos demais no pacote", "too many files in the pack").into());
        }
        let mut names = Vec::new();
        for i in 0..zip.len() {
            let entry = zip.by_index_raw(i).map_err(|e| e.to_string())?;
            names.push(entry.name().map(|n| n.replace('\\', "/")).unwrap_or_default());
        }
        Ok(Self { zip, names, read: 0 })
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        let index = self.names.iter().position(|n| n == path);
        let index = index.or_else(|| self.names.iter().position(|n| n.to_lowercase() == path.to_lowercase()));
        let entry =
            self.zip.by_index(index.ok_or_else(|| tf!("{path} não está no pacote", "{path} is not in the pack"))?);
        // O tamanho declarado pode mentir: conta o que sai de verdade.
        let limit = MAX_FILE.min(MAX_TOTAL - self.read);
        let mut bytes = Vec::new();
        let entry = entry.map_err(|e| format!("{path}: {e}"))?;
        entry.take(limit + 1).read_to_end(&mut bytes).map_err(|e| format!("{path}: {e}"))?;
        if bytes.len() as u64 > limit {
            return Err(tf!("{path} é grande demais", "{path} is too large"));
        }
        self.read += bytes.len() as u64;
        Ok(bytes)
    }

    /// O buddy da pasta `dir` (vazia = raiz, senão termina em `/`).
    fn buddy(&mut self, dir: &str, json: &str) -> Result<Bundle, String> {
        let text = self.read(json)?;
        let def: BuddyDef = serde_json::from_slice(&text).map_err(|e| format!("{json}: {e}"))?;
        let sheet = match &def.sheet {
            Some(name) => format!("{dir}{}", name.replace('\\', "/")),
            None => {
                let here = |n: &&String| {
                    n.strip_prefix(dir).is_some_and(|n| !n.contains('/') && n.to_lowercase().ends_with(".png"))
                };
                let mut found = self.names.iter().filter(here);
                match (found.next(), found.next()) {
                    (Some(only), None) => only.clone(),
                    _ => {
                        return Err(tf!(
                            "{json}: indique a imagem em \"sheet\"",
                            "{json}: name the image in \"sheet\""
                        ));
                    }
                }
            }
        };
        let png = self.read(&sheet)?;
        Bundle::gather(def, png, |name| self.read(&format!("{dir}{}", name.replace('\\', "/"))))
            .map_err(|e| format!("{json}: {e}"))
    }
}

/// Lê o pacote inteiro. Um buddy com problema invalida todos: melhor não
/// instalar pela metade.
pub fn read(path: &Path) -> Result<Vec<Bundle>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    read_from(file)
}

fn read_from(reader: impl Read + Seek) -> Result<Vec<Bundle>, String> {
    let mut source = Source::open(reader)?;
    let is_buddy = |name: &&String| {
        let file = name.rsplit('/').next().unwrap_or_default();
        // O macOS guarda cópias que não são os arquivos de verdade.
        file.eq_ignore_ascii_case("buddy.json") && !name.starts_with("__MACOSX/")
    };
    let found: Vec<String> = source.names.iter().filter(is_buddy).cloned().collect();
    if found.is_empty() {
        return Err(t!("não há nenhum buddy.json no pacote", "there is no buddy.json in the pack").into());
    }
    if found.len() > MAX_BUDDIES {
        return Err(tf!(
            "o pacote tem {} buddies; o máximo é {MAX_BUDDIES}",
            "the pack has {} buddies; the limit is {MAX_BUDDIES}",
            found.len()
        ));
    }
    found.iter().map(|json| source.buddy(&json[..json.len() - "buddy.json".len()], json)).collect()
}

/// Os nomes dos que já têm uma pasta em `buddies/`.
pub fn conflicts(base: &Path, pack: &[Bundle]) -> Vec<String> {
    pack.iter().filter(|b| library::home(base, &b.def.name).exists()).map(|b| b.def.name.clone()).collect()
}

/// Instala todos. Com `replace`, quem já existia é trocado; sem, os novos vão
/// para pastas ao lado. Devolve as pastas, e os motivos de quem não deu certo.
pub fn install(base: &Path, pack: &[Bundle], replace: bool) -> (Vec<PathBuf>, Vec<String>) {
    let (mut done, mut errors) = (Vec::new(), Vec::new());
    for bundle in pack {
        let home = library::home(base, &bundle.def.name);
        // Dois do mesmo pacote com o mesmo nome não se substituem.
        let replace = replace && !done.contains(&home);
        let folder = if replace { home } else { library::free_home(base, &bundle.def.name) };
        match library::create(base, &folder, bundle, replace) {
            Ok(()) => done.push(folder),
            Err(e) => errors.push(format!("{}: {e}", bundle.def.name)),
        }
    }
    (done, errors)
}

/// Grava um `.zip` com o buddy desta pasta, pronto para compartilhar.
pub fn export(folder: &Path, to: &Path) -> Result<(), String> {
    let bundle = Bundle::from_folder(folder)?;
    let zip = write_to(&[bundle]).map_err(|e| e.to_string())?;
    library::write(to, &zip)
}

fn write_to(bundles: &[Bundle]) -> zip::result::ZipResult<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    // O PNG já é comprimido, e o resto é pequeno.
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for bundle in bundles {
        for (name, bytes) in bundle.files() {
            zip.start_file(format!("{}/{name}", library::slug(&bundle.def.name)), options)?;
            zip.write_all(&bytes)?;
        }
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::library::tests::{JSON, bundle, png, temp};

    fn zip_of(files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap()
    }

    #[test]
    fn an_exported_buddy_installs_again() {
        let base = temp("pack");
        let (done, errors) = install(&base, &[bundle()], false);
        assert_eq!((done.len(), errors.len()), (1, 0));
        let file = base.join("pao.zip");
        export(&done[0], &file).unwrap();

        let pack = read(&file).unwrap();
        assert_eq!(conflicts(&base, &pack), ["Pão"]);
        let (copy, _) = install(&base, &pack, false);
        assert_eq!(copy, [base.join("buddies").join("pao-2")]);
        for name in ["buddy.json", "sheet.png", "pet.wav"] {
            assert_eq!(fs::read(done[0].join(name)).unwrap(), fs::read(copy[0].join(name)).unwrap(), "{name}");
        }
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn finds_buddies_at_any_depth() {
        let wav = crate::sound::tests::sample();
        let simple = JSON.replace(r#""sounds": { "pet": "oi.wav", "land": null },"#, "");
        let alone = simple.replace(r#""sheet": "a/b.png","#, "");
        let sheet = png(8, 4);
        let pack = read_from(zip_of(&[
            ("repo-main/leia-me.txt", b"oi"),
            ("repo-main/um/buddy.json", JSON.as_bytes()),
            ("repo-main/um/a/b.png", &sheet),
            ("repo-main/um/OI.wav", &wav),
            ("repo-main\\dois\\Buddy.json", alone.as_bytes()),
            ("repo-main\\dois\\qualquer.PNG", &sheet),
            ("__MACOSX/repo-main/um/buddy.json", b"lixo"),
        ]))
        .unwrap();
        assert_eq!(pack.len(), 2);
        assert_eq!((pack[0].sounds.len(), pack[1].sounds.len()), (1, 0));
        // Na raiz também vale.
        assert_eq!(read_from(zip_of(&[("buddy.json", alone.as_bytes()), ("x.png", &sheet)])).unwrap().len(), 1);
    }

    #[test]
    fn hostile_packs_are_refused_or_tamed() {
        let sheet = png(8, 4);
        let refused = |files: &[(&str, &[u8])]| read_from(zip_of(files)).unwrap_err();
        assert!(read_from(Cursor::new(b"nada".to_vec())).is_err());
        refused(&[("leia-me.txt", b"oi")]);
        refused(&[("a/buddy.json", b"{}")]);
        // Só vale o que está dentro do pacote, nunca o disco.
        let outside = JSON.replace("a/b.png", "C:/Windows/win.png");
        assert!(refused(&[("a/buddy.json", outside.as_bytes())]).contains("não está no pacote"));
        // Bomba: 40 MB de zeros ocupam poucos KB no zip.
        let bomb = vec![0; 40 << 20];
        let error = refused(&[("buddy.json", JSON.as_bytes()), ("a/b.png", &bomb)]);
        assert!(error.contains("grande demais"), "{error}");
        // Um nome que sai da pasta vira um nome comum.
        let escape = JSON.replace("Pão", "../../fora").replace("\"oi.wav\"", "null");
        let pack = read_from(zip_of(&[("buddy.json", escape.as_bytes()), ("a/b.png", &sheet)])).unwrap();
        let base = temp("hostile");
        assert_eq!(install(&base, &pack, false).0, [base.join("buddies").join("fora")]);
        fs::remove_dir_all(&base).unwrap();
    }
}
