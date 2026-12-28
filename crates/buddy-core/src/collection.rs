//! O modo história: quais buddies já apareceram e quais foram capturados.
//! Fica em `%APPDATA%\<id do app>\collection.json`, fora das configurações:
//! restaurar o padrão não apaga a coleção.

use std::collections::BTreeSet;
use std::fs;

use serde::{Deserialize, Serialize};

use crate::library::slug;
use crate::state;

const FILE: &str = "collection.json";

/// O que se sabe de um buddy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Unknown,
    /// Já apareceu na tela.
    Seen,
    Caught,
}

/// Pelos nomes, que não mudam quando entram buddies novos.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    /// Ligado agora. Desligado, nada muda na coleção.
    pub story: bool,
    seen: BTreeSet<String>,
    caught: BTreeSet<String>,
}

impl Collection {
    pub fn load() -> Self {
        let Some(path) = state::file(FILE) else { return Self::default() };
        let Ok(text) = fs::read_to_string(&path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            // Estragado: começa outra, mas guarda o arquivo.
            eprintln!("{FILE}: {e}");
            let _ = fs::rename(&path, path.with_extension("estragado.json"));
            Self::default()
        })
    }

    pub fn save(&self) {
        state::write(FILE, &serde_json::to_string_pretty(self).expect("só nomes e um booleano"));
    }

    pub fn progress(&self, name: &str) -> Progress {
        let name = slug(name);
        if self.caught.contains(&name) {
            Progress::Caught
        } else if self.seen.contains(&name) {
            Progress::Seen
        } else {
            Progress::Unknown
        }
    }

    /// `true` se é a primeira vez.
    pub fn see(&mut self, name: &str) -> bool {
        self.seen.insert(slug(name))
    }

    pub fn catch(&mut self, name: &str) {
        self.see(name);
        self.caught.insert(slug(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buddy_is_seen_then_caught() {
        let mut c = Collection::default();
        assert_eq!(c.progress("Bafomé Jr."), Progress::Unknown);
        assert!(c.see("Bafomé Jr.") && !c.see("bafome jr"));
        assert_eq!(c.progress("Bafomé Jr."), Progress::Seen);
        c.catch("Poring");
        assert_eq!(c.progress("Poring"), Progress::Caught);
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Collection>(&text).unwrap(), c);
        assert_eq!(serde_json::from_str::<Collection>("{}").unwrap(), Collection::default());
    }
}
