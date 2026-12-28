//! Desktop Buddy: o [`buddy_core`] com os buddies da pasta `buddies/`, que o
//! usuário pode trocar.

// Sem janela de console no build release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use buddy_core::{AppInfo, Content, Theme};

fn main() {
    buddy_core::run(AppInfo {
        id: "desktop-buddy",
        name: "Desktop Buddy",
        version: env!("CARGO_PKG_VERSION"),
        icon_resource: 101, // resources.rc
        icons: &[],         // os do motor
        emotes: &[],
        sounds: &[],
        theme: Theme::DEFAULT,
        story: false,
        hide: &[],
        content: Content::Folder(buddy_core::base_dir()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os buddies do repositório carregam, têm todas as animações e nenhum
    /// quadro vazio.
    #[test]
    fn bundled_buddies_have_every_animation() {
        let buddies = Content::Folder(env!("CARGO_MANIFEST_DIR").into()).inspect().unwrap();
        assert!(buddies.len() >= 4);
        for b in buddies {
            assert!(b.missing.is_empty() && b.empty_frames.is_empty(), "{b:?}");
        }
    }
}
