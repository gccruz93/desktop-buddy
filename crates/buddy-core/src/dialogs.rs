//! As janelas *Abrir* e *Salvar* do Windows. Elas param quem as chama, então
//! rodam em outra thread e a resposta volta como evento: os buddies continuam.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::{ptr, thread};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use winit::event_loop::EventLoopProxy;

use crate::app::UserEvent;
use crate::system::wide;

/// Um caminho pode ter até 32 mil caracteres.
const MAX_PATH: usize = 32_768;

pub enum Ask {
    Open,
    /// Com este nome sugerido.
    Save(String),
}

/// Pergunta por um arquivo `.{extension}` e manda `then(caminho)` ao app.
/// Desistir não manda nada. `owner` fica parada até a resposta.
pub fn ask(
    proxy: EventLoopProxy<UserEvent>,
    owner: Option<usize>,
    title: &'static str,
    extension: &'static str,
    ask: Ask,
    then: impl FnOnce(PathBuf) -> UserEvent + Send + 'static,
) {
    thread::spawn(move || {
        if let Some(path) = show(owner, title, extension, &ask) {
            let _ = proxy.send_event(then(path));
        }
    });
}

fn show(owner: Option<usize>, title: &str, extension: &str, ask: &Ask) -> Option<PathBuf> {
    let title = wide(title);
    // Pares "nome\0padrão\0", com mais um zero no fim.
    let filter = wide(&tf!("Arquivos .{extension}\0*.{extension}\0", "Files .{extension}\0*.{extension}\0"));
    let default = wide(extension);
    let mut file = vec![0u16; MAX_PATH];
    let mut flags = OFN_EXPLORER | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    if let Ask::Save(name) = ask {
        let name: Vec<u16> = name.encode_utf16().take(MAX_PATH - 1).collect();
        file[..name.len()].copy_from_slice(&name);
        flags |= OFN_OVERWRITEPROMPT;
    } else {
        flags |= OFN_FILEMUSTEXIST;
    }
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.map_or(ptr::null_mut(), |h| h as HWND),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: default.as_ptr(),
        Flags: flags,
        ..Default::default()
    };
    // SAFETY: a estrutura é válida e os textos, terminados em zero, vivem até
    // depois da chamada; `file` tem o tamanho informado.
    let chosen = unsafe {
        match ask {
            Ask::Open => GetOpenFileNameW(&mut options),
            Ask::Save(_) => GetSaveFileNameW(&mut options),
        }
    };
    let len = file.iter().position(|&c| c == 0)?;
    (chosen != 0 && len > 0).then(|| OsString::from_wide(&file[..len]).into())
}
