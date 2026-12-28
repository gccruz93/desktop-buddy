//! O idioma do app. Cada texto que o usuário lê é escrito nos dois, lado a
//! lado, com [`t!`] ou [`tf!`]: esquecer um deles não compila.

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// `language` do `config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    /// O do Windows: português, se for o dele, ou inglês.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "pt-BR")]
    Portuguese,
    #[serde(rename = "en")]
    English,
}

impl Language {
    pub fn is_english(self) -> bool {
        match self {
            Self::Auto => !windows_is_portuguese(),
            Self::Portuguese => false,
            Self::English => true,
        }
    }
}

fn windows_is_portuguese() -> bool {
    /// Os 10 bits de baixo são a língua; os outros, o país.
    const PORTUGUESE: u16 = 0x16;
    // SAFETY: não recebe nada.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == PORTUGUESE }
}

#[cfg(not(test))]
mod current {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ENGLISH: AtomicBool = AtomicBool::new(false);

    pub fn get() -> bool {
        ENGLISH.load(Ordering::Relaxed)
    }

    pub fn set(english: bool) {
        ENGLISH.store(english, Ordering::Relaxed);
    }
}

/// Nos testes, um por thread: eles rodam juntos.
#[cfg(test)]
mod current {
    use std::cell::Cell;

    thread_local!(static ENGLISH: Cell<bool> = const { Cell::new(false) });

    pub fn get() -> bool {
        ENGLISH.get()
    }

    pub fn set(english: bool) {
        ENGLISH.set(english);
    }
}

pub fn english() -> bool {
    current::get()
}

/// Passa a valer nos próximos textos. `true` = mudou.
pub fn set(language: Language) -> bool {
    let changed = language.is_english() != english();
    current::set(language.is_english());
    changed
}

/// Um texto fixo: português, inglês.
macro_rules! t {
    ($pt:literal, $en:literal) => {
        if $crate::lang::english() { $en } else { $pt }
    };
}

/// Um `format!` com o texto nos dois idiomas e os mesmos valores.
macro_rules! tf {
    ($pt:literal, $en:literal $(, $($value:tt)*)?) => {
        if $crate::lang::english() { format!($en $(, $($value)*)?) } else { format!($pt $(, $($value)*)?) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_follow_the_language() {
        let text = |n: u32| (t!("Sair", "Quit"), tf!("{} quadros", "{} frames", n));
        assert_eq!(text(2), ("Sair", "2 quadros".to_owned()));
        assert!(set(Language::English) && !set(Language::English));
        assert_eq!(text(2), ("Quit", "2 frames".to_owned()));
        assert!(set(Language::Portuguese));
    }

    #[test]
    fn buddies_have_a_name_in_each_language() {
        let mut def: crate::config::BuddyDef = serde_json::from_str(
            r#"{ "name": "Lunático", "speed": 1, "steps": { "min": 1, "max": 1 }, "info": [["Raça", "Bruto"]],
                 "en": { "name": "Lunatic", "info": [["Race", "Brute"]] },
                 "frames": { "width": 8, "height": 8, "walk": { "row": 0, "count": 1, "fps": 1 } } }"#,
        )
        .unwrap();
        assert_eq!((def.label(), def.facts()[0].0.as_str()), ("Lunático", "Raça"));
        set(Language::English);
        assert_eq!((def.label(), def.facts()[0].0.as_str()), ("Lunatic", "Race"));
        def.en = None;
        assert_eq!((def.label(), def.facts()[0].0.as_str()), ("Lunático", "Raça"));
    }

    #[test]
    fn names_in_the_file() {
        for (text, language) in
            [("\"auto\"", Language::Auto), ("\"pt-BR\"", Language::Portuguese), ("\"en\"", Language::English)]
        {
            assert_eq!(serde_json::from_str::<Language>(text).unwrap(), language);
            assert_eq!(serde_json::to_string(&language).unwrap(), text);
        }
    }
}
