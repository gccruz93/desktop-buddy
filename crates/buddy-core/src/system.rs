//! Integração com o Windows: avisos de erro, relógio e instância única.
//!
//! O build release não tem console, então os erros aparecem numa caixa de
//! mensagem. No debug eles vão só para o stderr.

use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::{ptr, thread};

use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW};

/// Texto para as funções do Windows, terminado em zero.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Quem é o app, dito uma vez ao abrir: [`warn`] é chamado de qualquer lugar
/// (até de um panic), sem ter de onde receber isso.
static IDENTITY: OnceLock<(&'static str, &'static str)> = OnceLock::new();

pub fn set_identity(id: &'static str, name: &'static str) {
    let _ = IDENTITY.set((id, name));
}

/// Nome técnico (`AppInfo::id`).
pub fn app_id() -> &'static str {
    IDENTITY.get().map_or("buddy-core", |i| i.0)
}

/// Nome mostrado ao usuário (`AppInfo::name`).
pub fn app_name() -> &'static str {
    IDENTITY.get().map_or("Buddy", |i| i.1)
}

/// Imprime o aviso e, no release, mostra uma caixa. Bloqueia até o OK.
pub fn warn(message: &str) {
    eprintln!("{message}");
    if cfg!(debug_assertions) {
        return;
    }
    let (text, title) = (wide(message), wide(app_name()));
    // SAFETY: os dois textos terminam em zero e vivem durante a chamada.
    unsafe {
        MessageBoxW(ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
    }
}

/// Como [`warn`], mas sem parar quem chamou: a caixa abre em outra thread.
pub fn warn_async(message: String) {
    thread::spawn(move || warn(&message));
}

/// Abre a pasta no Explorer.
pub fn open_folder(path: &Path) {
    // O Explorer separa argumentos por vírgula: o caminho vai sempre entre
    // aspas (que não existem em nomes de arquivo do Windows).
    let quoted = format!("\"{}\"", path.display());
    if let Err(e) = Command::new("explorer").raw_arg(quoted).spawn() {
        warn_async(tf!("Não foi possível abrir {}:\n\n{e}", "Could not open {}:\n\n{e}", path.display()));
    }
}

/// Manda a pasta para a Lixeira.
pub fn recycle(path: &Path) -> Result<(), String> {
    // A lista de caminhos termina com um zero a mais.
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };
    // SAFETY: a estrutura é válida e `from` vive durante a chamada.
    let code = unsafe { SHFileOperationW(&mut operation) };
    if code == 0 && operation.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(tf!(
            "não foi possível mandar {} para a Lixeira (erro {code})",
            "could not send {} to the Recycle Bin (error {code})",
            path.display()
        ))
    }
}

/// O que importa do relógio do computador, no fuso dele.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocalTime {
    /// De 1 a 12.
    pub month: u32,
    /// De 0 a 23.
    pub hour: u32,
}

impl LocalTime {
    pub fn now() -> Self {
        // SAFETY: a função só preenche a estrutura passada.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            GetLocalTime(&mut t);
            t
        };
        Self { month: t.wMonth.into(), hour: t.wHour.into() }
    }

    /// `mês-diaThora`, como em `12-25T23`.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, hour) = text.split_once('T')?;
        let (month, _day) = date.split_once('-')?;
        let time = Self { month: month.parse().ok()?, hour: hour.parse().ok()? };
        ((1..=12).contains(&time.month) && time.hour < 24).then_some(time)
    }
}

/// `true` se esta é a única instância. A marca vale até o processo terminar.
pub fn claim_single_instance() -> bool {
    let name = wide(&format!("Local\\{}-instance", app_id()));
    // SAFETY: `name` termina em zero. O handle fica aberto de propósito: o
    // Windows o fecha quando o processo sai.
    unsafe {
        let handle = CreateMutexW(ptr::null(), 0, name.as_ptr());
        // Se não deu para criar, melhor abrir do que impedir o uso.
        handle.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// O tempo máximo entre os dois cliques de um clique duplo, nesta conta do Windows.
pub fn double_click_time() -> Duration {
    // SAFETY: só lê uma configuração.
    Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_can_be_read_and_faked() {
        let now = LocalTime::now();
        assert!((1..=12).contains(&now.month) && now.hour < 24, "{now:?}");
        assert_eq!(LocalTime::parse("12-25T23"), Some(LocalTime { month: 12, hour: 23 }));
        for bad in ["", "12-25", "13-01T10", "12-25T24", "xT1"] {
            assert_eq!(LocalTime::parse(bad), None, "{bad}");
        }
    }
}
