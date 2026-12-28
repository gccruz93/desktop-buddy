//! Motor dos buddies: tudo menos o conteúdo. Um app diz quem é e de onde vêm
//! os buddies ([`AppInfo`]) e chama [`run`].
//!
//! ```no_run
//! # const JSON: &str = "";
//! # const PNG: &[u8] = &[];
//! use buddy_core::{AppInfo, Content, EmbeddedBuddy, Sayings, Theme};
//!
//! buddy_core::run(AppInfo {
//!     id: "meu-buddy",
//!     name: "Meu Buddy",
//!     version: env!("CARGO_PKG_VERSION"),
//!     icon_resource: 101,
//!     // JSON e PNG: `include_str!` e `include_bytes!`.
//!     icons: &[],
//!     emotes: &[],
//!     sounds: &[],
//!     theme: Theme::DEFAULT,
//!     story: false,
//!     hide: &[],
//!     content: Content::Embedded {
//!         config: "{}",
//!         buddies: &[EmbeddedBuddy { json: JSON, sheet: PNG, sounds: &[], images: &[] }],
//!         maps: "[]",
//!         music: &[],
//!         sayings: Sayings::NONE,
//!     },
//! });
//! ```

#[macro_use]
mod lang;

mod app;
mod art;
mod behaviors;
mod buddy;
mod collection;
mod computer;
mod config;
mod content;
mod cursors;
mod debug;
mod decor;
mod dialogs;
mod editor;
mod fullscreen;
mod gpu;
mod input;
mod ledges;
mod library;
mod maps;
mod monitors;
mod music;
mod overlay;
mod pack;
mod pane;
mod perf;
mod sayings;
mod scene;
mod settings;
mod sound;
mod state;
mod system;
mod text;
mod theme;
mod tray;
mod widgets;
mod windows;

use winit::event_loop::EventLoop;

use app::{App, Options, UserEvent};

pub use art::{Icon, IconArt, check_icons};
pub use config::base_dir;
pub use content::{BuddyReport, Content, EmbeddedBuddy};
pub use cursors::Cursors;
pub use sayings::Sayings;
pub use sound::{Sound, SoundClip, check_sounds};
pub use theme::{Colors, Font, Piece, Rgb, Skin, Speech, Texts, Theme, check_theme};

/// Algo do motor que nem todo app quer oferecer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Ball,
    Costumes,
}

/// O que muda de um app para outro.
#[derive(Debug, Clone)]
pub struct AppInfo {
    /// Nome técnico, único por app: pasta em `%APPDATA%` e instância única.
    /// Mudar faz o app esquecer o que foi escolhido nas configurações.
    pub id: &'static str,
    /// Nome mostrado nas configurações, na bandeja e nos avisos.
    pub name: &'static str,
    pub version: &'static str,
    /// Número do ícone da bandeja nos recursos do `.exe` (o `build.rs` do app
    /// precisa embuti-lo).
    pub icon_resource: u16,
    /// Desenhos pequenos do app; os que faltarem são os do motor.
    pub icons: &'static [IconArt],
    /// Cada buddy mostra um qualquer destes de vez em quando ([`IconArt::emote`]).
    pub emotes: &'static [IconArt],
    /// Sons do app; os que faltarem são os do motor.
    pub sounds: &'static [SoundClip],
    /// A aparência das janelas; [`Theme::DEFAULT`] é a do motor.
    pub theme: Theme,
    /// Tem o modo história: capturar cada buddy com um clique duplo e montar
    /// a coleção.
    pub story: bool,
    /// O que não aparece nas configurações. Para ficar desligado, desligue
    /// também no `config.json` do app.
    pub hide: &'static [Feature],
    pub content: Content,
}

/// Abre o app e só volta quando ele fecha. Erros aparecem num aviso.
///
/// Opções da linha de comando: `--settings` (abre as configurações),
/// `--editor` (abre o editor de buddies),
/// `--fps-log`, `--bench`, `--show-areas` e `--now=mês-diaThora`.
pub fn run(info: AppInfo) {
    system::set_identity(info.id, info.name);
    // Até a configuração ser lida, o do Windows.
    lang::set(Default::default());
    // Falhas inesperadas (panics) também precisam aparecer no release.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        default_hook(panic);
        system::warn(&tf!("Erro inesperado:\n\n{panic}", "Unexpected error:\n\n{panic}"));
    }));

    if !system::claim_single_instance() {
        system::warn(&tf!(
            "O {} já está aberto. Procure o ícone na bandeja.",
            "{} is already running. Look for its icon in the tray.",
            info.name
        ));
        return;
    }
    if let Err(e) = start(info) {
        system::warn(&tf!("Não foi possível iniciar:\n\n{e}", "Could not start:\n\n{e}"));
        std::process::exit(1);
    }
}

fn start(info: AppInfo) -> Result<(), Box<dyn std::error::Error>> {
    // `--fps-log` imprime no stderr os quadros por segundo de cada monitor.
    // `--bench` fixa os buddies e o sorteio e imprime quanto cada parte gasta.
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    // `--now=12-25T23` finge o mês, o dia e a hora (chapéus e hora de dormir).
    let now = std::env::args().find_map(|a| system::LocalTime::parse(a.strip_prefix("--now=")?));
    let options = Options {
        fps_log: has("--fps-log"),
        bench: has("--bench"),
        show_areas: has("--show-areas"),
        settings: has("--settings"),
        editor: has("--editor"),
        fixed_time: now,
    };

    art::install(info.icons, info.emotes)?;
    theme::install(info.theme)?;
    let sounds = sound::load(info.sounds)?;
    let app_config = info.content.config()?;
    lang::set(app_config.language);
    let (kinds, errors) = info.content.buddies();
    eprintln!("{} buddy(s) carregado(s)", kinds.len());
    if !errors.is_empty() {
        // Sem bloquear: quem carregou aparece sem esperar o OK.
        system::warn_async(config::ignored_message(&errors));
    } else if kinds.is_empty() {
        system::warn_async(info.content.empty_message());
    }

    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let instance = gpu::create_instance(event_loop.owned_display_handle());

    let mut app = App::new(event_loop.create_proxy(), instance, info, app_config, kinds, sounds, options);
    event_loop.run_app(&mut app)?;
    Ok(())
}
