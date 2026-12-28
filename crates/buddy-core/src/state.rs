//! O que foi escolhido na janela de configurações, guardado entre execuções
//! em `%APPDATA%\<id do app>\state.json`. O `config.json` é do usuário: o app
//! nunca escreve nele.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::{self, AppConfig, Extras};
use crate::system;

/// Vazio = nada escolhido, vale o `config.json`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    /// No lugar do `config.json` inteiro.
    pub config: Option<AppConfig>,
    /// O nome do mapa.
    pub map: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// O `config.json` de quando se escolheu. Se ele mudar, vale a edição mais
    /// nova: as escolhas são esquecidas.
    base: AppConfig,
    choices: SavedChoices,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedChoices {
    config: Option<AppConfig>,
    map: Option<String>,
    /// Só nos arquivos de quando as escolhas eram feitas no menu da bandeja.
    #[serde(skip_serializing)]
    interactive: Option<bool>,
    #[serde(skip_serializing)]
    extras: Option<Extras>,
}

fn encode(choices: Choices, file: &AppConfig) -> String {
    let Choices { config, map } = choices;
    let saved = Saved { base: *file, choices: SavedChoices { config, map, ..Default::default() } };
    serde_json::to_string_pretty(&saved).expect("só números e booleanos")
}

/// Arquivo estragado, ou de outra configuração: nenhuma escolha.
fn decode(text: &str, file: &AppConfig) -> Choices {
    let Ok(Saved { base, choices }) = serde_json::from_str::<Saved>(text) else { return Choices::default() };
    if base != *file {
        return Choices::default();
    }
    let SavedChoices { mut config, map, interactive, extras } = choices;
    if interactive.is_some() || extras.is_some() {
        let old = config.get_or_insert(*file);
        old.interactive = interactive.unwrap_or(old.interactive);
        old.extras = extras.unwrap_or(old.extras);
    }
    Choices { config: config.filter(|c| config::check_app_config(c, "state.json").is_ok()), map }
}

/// Um arquivo do app em `%APPDATA%`.
pub fn file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(system::app_id()).join(name))
}

/// `file` é o que está no `config.json`.
pub fn load(file: &AppConfig) -> Choices {
    self::file("state.json")
        .and_then(|p| fs::read_to_string(p).ok())
        .map_or_else(Choices::default, |text| decode(&text, file))
}

/// Se não der para gravar, a escolha só vale até fechar o app.
pub fn save(choices: Choices, file: &AppConfig) {
    write("state.json", &encode(choices, file));
}

/// Grava um arquivo do app inteiro de uma vez: ou fica o antigo, ou o novo.
pub fn write(name: &str, text: &str) {
    let Some(path) = self::file(name) else { return };
    let folder = path.parent().expect("o caminho tem pasta");
    let result = fs::create_dir_all(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))
        .and_then(|()| crate::library::write(&path, text.as_bytes()));
    if let Err(e) = result {
        eprintln!("não foi possível gravar {name}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_survive_until_the_file_changes() {
        let mut file = AppConfig { volume: 0.3, ..Default::default() };
        let chosen = AppConfig { interactive: false, lifetime: None, max_fps: Some(45.0), volume: 0.15, ..file };
        let choices = Choices { config: Some(chosen), map: Some("Geffen".into()) };
        let text = encode(choices.clone(), &file);
        assert_eq!(decode(&text, &file), choices);
        file.max_buddies += 1;
        assert_eq!(decode(&text, &file), Choices::default());
        assert_eq!(decode("{ errado", &file), Choices::default());
    }

    #[test]
    fn nonsense_in_the_saved_config_is_ignored() {
        let file = AppConfig::default();
        let bad = AppConfig { min_buddies: 9, max_buddies: 2, ..file };
        let text = encode(Choices { config: Some(bad), map: Some("Geffen".into()) }, &file);
        assert_eq!(decode(&text, &file), Choices { map: Some("Geffen".into()), ..Default::default() });
    }

    #[test]
    fn choices_from_when_there_was_a_pomodoro_still_count() {
        let old = r#"{ "base": { "pomodoro": { "work": 25, "rest": 5 } },
                       "choices": { "config": { "volume": 0.1, "pomodoro": { "work": 50, "rest": 5 } } } }"#;
        let config = Some(AppConfig { volume: 0.1, ..Default::default() });
        assert_eq!(decode(old, &AppConfig::default()), Choices { config, ..Default::default() });
    }

    #[test]
    fn choices_made_in_the_old_tray_menu_still_count() {
        let old = r#"{ "base": { "interactive": true, "min_buddies": 1, "max_buddies": 3 },
                       "choices": { "interactive": false, "count": 2 } }"#;
        let config = Some(AppConfig { interactive: false, ..Default::default() });
        assert_eq!(decode(old, &AppConfig::default()), Choices { config, map: None });
    }
}
