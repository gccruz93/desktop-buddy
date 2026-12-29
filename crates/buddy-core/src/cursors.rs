//! Os cursores do app no lugar dos do Windows, só em cima das nossas janelas e
//! dos buddies.
//!
//! O winit não aceita cursores animados, então a janela é que responde ao
//! Windows quando ele pergunta qual mostrar.

use std::ptr;
use std::sync::OnceLock;

use egui::CursorIcon;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, HTCLIENT, SetCursor, WM_NCDESTROY, WM_SETCURSOR,
};

use crate::theme::theme;

/// Arquivos `.ani` inteiros (`include_bytes!`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cursors {
    /// O normal, nas janelas.
    pub arrow: &'static [u8],
    /// Em cima do que se clica.
    pub hand: &'static [u8],
    /// Com o botão do mouse apertado ali.
    pub hand_down: &'static [u8],
    /// Em cima de um buddy.
    pub grab: &'static [u8],
    /// Enquanto ele é carregado.
    pub grab_down: &'static [u8],
    /// Em cima de um buddy que o clique ataca.
    pub sword: &'static [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Arrow,
    Hand,
    HandDown,
    Grab,
    GrabDown,
    Sword,
}

impl Kind {
    /// `None` = não temos um: fica o do Windows (texto, redimensionar...).
    fn of(icon: CursorIcon, down: bool) -> Option<Self> {
        match icon {
            CursorIcon::Default => Some(Self::Arrow),
            CursorIcon::PointingHand => Some(if down { Self::HandDown } else { Self::Hand }),
            CursorIcon::Grab | CursorIcon::Grabbing => Some(if down { Self::GrabDown } else { Self::Grab }),
            _ => None,
        }
    }
}

/// Versão do formato que o Windows pede para recursos de ícone e cursor.
const RESOURCE_VERSION: u32 = 0x0003_0000;
const SUBCLASS: usize = 1;

/// Entrega o arquivo ao Windows; `None` se ele não o aceita.
fn load(ani: &[u8]) -> Option<usize> {
    if !(ani.starts_with(b"RIFF") && ani.get(8..12) == Some(b"ACON")) {
        return None;
    }
    let size = u32::try_from(ani.len()).ok()?;
    // SAFETY: `ani` vale durante a chamada, e o Windows copia o que precisa.
    let cursor = unsafe { CreateIconFromResourceEx(ani.as_ptr(), size, 0, RESOURCE_VERSION, 0, 0, 0) };
    (!cursor.is_null()).then_some(cursor as usize)
}

/// Todos, na ordem de [`Kind`].
fn load_all(cursors: &Cursors) -> Result<[usize; 6], String> {
    let one = |name: &str, ani| {
        load(ani).ok_or_else(|| tf!("{name}: não é um cursor .ani válido", "{name}: not a valid .ani cursor"))
    };
    Ok([
        one("arrow", cursors.arrow)?,
        one("hand", cursors.hand)?,
        one("hand_down", cursors.hand_down)?,
        one("grab", cursors.grab)?,
        one("grab_down", cursors.grab_down)?,
        one("sword", cursors.sword)?,
    ])
}

pub fn check(cursors: &Cursors) -> Result<(), String> {
    load_all(cursors).map(|_| ())
}

/// O cursor do app, carregado uma vez e usado até o fim.
fn handle(kind: Kind) -> Option<usize> {
    static LOADED: OnceLock<Option<[usize; 6]>> = OnceLock::new();
    LOADED.get_or_init(|| load_all(theme().cursors.as_ref()?).ok()).map(|all| all[kind as usize])
}

/// Mostra `kind` quando o mouse está na janela; `None` devolve ao winit a
/// escolha. `now` = já, sem esperar o mouse se mexer: ele está nela.
pub fn set(window: HWND, kind: Option<Kind>, now: bool) {
    let cursor = kind.and_then(handle).unwrap_or(0);
    // SAFETY: a janela é nossa e desta thread; o cursor nunca é destruído.
    unsafe {
        SetWindowSubclass(window, Some(answer), SUBCLASS, cursor);
        if now && cursor != 0 {
            SetCursor(ptr::with_exposed_provenance_mut(cursor));
        }
    }
}

/// Troca pelo nosso o cursor que o egui pediu. O que volta é o que o winit
/// deve mostrar. `inside` = o mouse está na janela; `down` = com o botão
/// apertado.
pub fn replace(window: HWND, icon: CursorIcon, inside: bool, down: bool) -> CursorIcon {
    if theme().cursors.is_none() {
        return icon;
    }
    let kind = Kind::of(icon, down);
    set(window, kind, inside);
    // Sempre o mesmo, para o winit não pôr o dele por cima.
    if kind.is_some() { CursorIcon::Default } else { icon }
}

unsafe extern "system" fn answer(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    cursor: usize,
) -> LRESULT {
    // SAFETY: chamada pelo Windows, com a janela viva.
    unsafe {
        match message {
            WM_SETCURSOR if cursor != 0 && (lparam & 0xFFFF) as u32 == HTCLIENT => {
                SetCursor(ptr::with_exposed_provenance_mut(cursor));
                return 1;
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(window, Some(answer), id);
            }
            _ => {}
        }
        DefSubclassProc(window, message, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_animated_cursors_load() {
        assert_eq!(load(b""), None);
        assert_eq!(load(b"\x89PNG\r\n\x1a\n0000"), None);
        assert_eq!(load(b"RIFF\x04\0\0\0ACON"), None);
    }

    #[test]
    fn what_we_lack_stays_with_windows() {
        let of = |icon| [false, true].map(|down| Kind::of(icon, down));
        assert_eq!(of(CursorIcon::Default), [Some(Kind::Arrow); 2]);
        assert_eq!(of(CursorIcon::PointingHand), [Some(Kind::Hand), Some(Kind::HandDown)]);
        assert_eq!(of(CursorIcon::Grab), [Some(Kind::Grab), Some(Kind::GrabDown)]);
        assert_eq!(of(CursorIcon::Text), [None; 2]);
    }
}
