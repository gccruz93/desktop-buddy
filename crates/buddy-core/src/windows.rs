//! Leitura das janelas de outros programas. Uma só leitura serve à tela cheia
//! ([`crate::fullscreen`]) e aos buddies que sobem nelas ([`crate::ledges`]).

use std::mem::size_of;

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use windows_sys::core::BOOL;

use crate::buddy::Rect;

/// Janelas do próprio Windows: área de trabalho, barra de tarefas, Iniciar e
/// busca (CoreWindow), Alt+Tab e visão de tarefas.
const SHELL_CLASSES: [&str; 8] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
];

/// O que interessa de uma janela visível de outro programa.
#[derive(Clone, Copy, Debug)]
pub struct WindowInfo {
    /// Identifica a janela entre leituras.
    pub id: usize,
    /// Retângulo inteiro, com a borda invisível de redimensionar.
    pub rect: Rect,
    /// Retângulo desenhado, sem essa borda.
    pub frame: Rect,
    /// Maximizada e com barra de título: janela comum, mesmo quando cobre o
    /// monitor todo (monitor sem barra de tarefas, ou barra oculta).
    pub maximized: bool,
    /// Flutuante (sempre no topo) ou filha de outra janela (diálogo, menu).
    pub floating: bool,
}

struct Scan<'a> {
    /// As janelas nossas que contam.
    ours: &'a [usize],
    found: Vec<WindowInfo>,
}

/// As janelas de agora, da frente para o fundo. Das nossas, só `ours` (as
/// configurações e o editor: os buddies também sobem nelas).
pub fn scan(ours: &[usize]) -> Vec<WindowInfo> {
    let mut scan = Scan { ours, found: Vec::new() };
    // SAFETY: `scan` vive durante toda a chamada e só o callback o usa.
    unsafe {
        EnumWindows(Some(visit), &raw mut scan as LPARAM);
    }
    scan.found
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` é o `Scan` criado por `scan`.
    let scan = unsafe { &mut *(data as *mut Scan) };
    scan.found.extend(inspect(hwnd, scan.ours));
    1
}

/// Retângulo desenhado, agora, da janela com este [`WindowInfo::id`]. Bem mais
/// barato que ler todas.
pub fn frame(id: usize) -> Option<Rect> {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    // SAFETY: `r` é um RECT válido, do tamanho informado; se a janela não
    // existe mais, a consulta falha sem efeito.
    let hr =
        unsafe { DwmGetWindowAttribute(id as HWND, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut r).cast(), size) };
    (hr == 0).then(|| to_rect(r))
}

fn to_rect(r: RECT) -> Rect {
    Rect { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 }
}

/// `None` para janelas que não contam: invisíveis, nossas, do sistema, ou
/// sobreposições que deixam o mouse passar (ex.: overlay da placa de vídeo).
fn inspect(hwnd: HWND, ours: &[usize]) -> Option<WindowInfo> {
    // SAFETY: consultas sobre um handle vindo do EnumWindows (se a janela
    // sumir no meio, falham sem efeito); os ponteiros apontam para variáveis
    // locais com o tamanho informado.
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, &mut process);
        if process == GetCurrentProcessId() && !ours.contains(&(hwnd as usize)) {
            return None;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex_style & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
            return None;
        }
        // "Cloaked": apps suspensos ou em outra área de trabalho virtual.
        let mut cloaked = 0u32;
        let size = size_of::<u32>() as u32;
        if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size) == 0 && cloaked != 0 {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        if SHELL_CLASSES.contains(&class.as_str()) {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        Some(WindowInfo {
            id: hwnd as usize,
            rect: to_rect(r),
            frame: frame(hwnd as usize).unwrap_or(to_rect(r)),
            maximized: IsZoomed(hwnd) != 0 && style & WS_CAPTION == WS_CAPTION,
            floating: ex_style & WS_EX_TOPMOST != 0 || !GetWindow(hwnd, GW_OWNER).is_null(),
        })
    }
}
