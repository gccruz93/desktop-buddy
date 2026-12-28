//! Posição global do mouse.
//!
//! As janelas normalmente deixam o mouse atravessar, então não recebem
//! eventos de movimento. O loop principal pergunta a posição ao Windows a
//! cada quadro, para saber se o cursor está em cima de algum buddy. Sem
//! hooks globais: o app não vê o teclado nem atrasa a entrada de ninguém.

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// Cursor em pixels da área de trabalho virtual. `None` quando o Windows não
/// informa (ex.: tela bloqueada ou aviso do UAC).
pub fn cursor_position() -> Option<[f32; 2]> {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` é um POINT válido e exclusivo durante a chamada.
    let ok = unsafe { GetCursorPos(&mut p) };
    (ok != 0).then_some([p.x as f32, p.y as f32])
}
