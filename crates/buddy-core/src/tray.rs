//! Ícone na bandeja: o clique esquerdo abre as configurações
//! ([`crate::settings`]) e o direito mostra só *Sair*, que funciona mesmo se a
//! janela não puder abrir (sem GPU, por exemplo).

use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

use crate::AppInfo;
use crate::app::UserEvent;

pub struct Tray {
    // Precisa ficar vivo: quando é dropado, o ícone some da bandeja.
    icon: TrayIcon,
    exit: MenuItem,
}

fn exit_text() -> &'static str {
    t!("Sair", "Quit")
}

/// Onde foi o clique que abre as configurações: o meio do topo do ícone.
fn open_at(event: &TrayIconEvent) -> Option<[f32; 2]> {
    match event {
        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } => {
            Some([rect.position.x as f32 + rect.size.width as f32 / 2.0, rect.position.y as f32])
        }
        _ => None,
    }
}

impl Tray {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        info: &AppInfo,
        tooltip: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let exit = MenuItem::with_id("exit", exit_text(), true, None);
        menu.append(&exit)?;

        let clicks = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let Some(at) = open_at(&event) {
                let _ = clicks.send_event(UserEvent::OpenSettings(Some(at)));
            }
        }));
        MenuEvent::set_event_handler(Some(move |_| {
            let _ = proxy.send_event(UserEvent::Exit);
        }));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(tooltip)
            .with_icon(Icon::from_resource(info.icon_resource, None)?)
            .build()?;
        Ok(Self { icon, exit })
    }

    /// O idioma mudou.
    pub fn translate(&self, tooltip: &str) {
        self.exit.set_text(exit_text());
        self.set_tooltip(tooltip);
    }

    pub fn set_tooltip(&self, tooltip: &str) {
        if let Err(e) = self.icon.set_tooltip(Some(tooltip)) {
            eprintln!("não foi possível atualizar a dica da bandeja: {e}");
        }
    }
}
