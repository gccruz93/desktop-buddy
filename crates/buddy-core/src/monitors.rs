//! Lista de monitores e o que fazer quando ela muda (resolução, monitor
//! ligado ou desligado, barra de tarefas movida ou redimensionada).
//!
//! O winit não avisa dessas mudanças, então o `App` compara a lista uma vez
//! por segundo. A leitura vai direto no Windows: as consultas do winit dão
//! `panic` se o monitor some no meio delas.

use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::core::BOOL;

use crate::buddy::Rect;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// Nome do dispositivo (`\\.\DISPLAY1`): identifica o monitor entre leituras.
    pub name: String,
    pub rect: Rect,
    /// Área útil do monitor (sem a barra de tarefas): onde os buddies vivem.
    pub work: Rect,
    pub refresh_hz: f32,
    /// Escala de exibição do Windows (1.0 = 100%, 1.5 = 150%).
    pub scale: f32,
}

/// Monitores ligados agora, em pixels físicos. Lista vazia = sem informação
/// confiável (suspensão, troca de sessão, monitor sumindo): tente mais tarde.
pub fn enumerate() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `handles` vive durante toda a chamada e só o callback o usa.
    let ok = unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(collect), &raw mut handles as LPARAM) };
    if ok == 0 {
        return Vec::new();
    }
    handles.into_iter().map(query).collect::<Option<_>>().unwrap_or_default()
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` é o `Vec` passado por `enumerate`.
    unsafe { (*(data as *mut Vec<HMONITOR>)).push(monitor) };
    1
}

fn query(handle: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` é um MONITORINFOEXW válido, com `cbSize` preenchido.
    if unsafe { GetMonitorInfoW(handle, (&raw mut info).cast::<MONITORINFO>()) } == 0 {
        return None;
    }
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    // SAFETY: `szDevice` termina em zero e `mode` tem `dmSize` preenchido.
    let ok = unsafe { EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) };
    // 0 e 1 querem dizer "taxa padrão do hardware".
    let hz = if ok != 0 && mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency as f32 } else { 60.0 };

    let rect =
        |r: RECT| Rect { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 };
    let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
    let monitor = Monitor {
        name: String::from_utf16_lossy(&info.szDevice[..len]),
        rect: rect(info.monitorInfo.rcMonitor),
        work: rect(info.monitorInfo.rcWork),
        refresh_hz: hz.clamp(24.0, 1000.0),
        scale: scale_of(handle),
    };
    (monitor.rect.width() > 0.0 && monitor.rect.height() > 0.0).then_some(monitor)
}

/// Escala do monitor. Depende de o processo ser "per-monitor DPI aware" (o
/// winit liga isso ao criar o loop de eventos). Em caso de erro, 100%.
fn scale_of(handle: HMONITOR) -> f32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: `x` e `y` são válidos e exclusivos durante a chamada.
    let hr = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    if hr >= 0 && x > 0 { x as f32 / 96.0 } else { 1.0 }
}

/// Área útil para onde vai um buddy que vivia em `area` quando os monitores
/// passam de `old` para `new`: a do mesmo monitor, se ele continua ligado;
/// senão, a mais próxima de onde ele estava. `new` não pode ser vazio.
pub fn new_home(area: Rect, old: &[Monitor], new: &[Monitor]) -> Rect {
    let same = old.iter().find(|m| m.work == area).and_then(|o| new.iter().find(|n| n.name == o.name));
    if let Some(monitor) = same {
        return monitor.work;
    }
    let center = [(area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0];
    nearest(center, new.iter().map(|m| (m.work, m.work))).expect("há pelo menos um monitor")
}

/// Valor do item cujo retângulo está mais perto do ponto (ou o contém).
pub fn nearest<T>(p: [f32; 2], items: impl Iterator<Item = (Rect, T)>) -> Option<T> {
    let dist = |r: &Rect| {
        let dx = (r.left - p[0]).max(0.0).max(p[0] - r.right);
        let dy = (r.top - p[1]).max(0.0).max(p[1] - r.bottom);
        dx * dx + dy * dy
    };
    items.min_by(|a, b| dist(&a.0).total_cmp(&dist(&b.0))).map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect { left, top, right, bottom }
    }

    /// Monitor com barra de tarefas embaixo.
    fn monitor(name: &str, left: f32, width: f32, height: f32) -> Monitor {
        Monitor {
            name: name.into(),
            rect: rect(left, 0.0, left + width, height),
            work: rect(left, 0.0, left + width, height - 48.0),
            refresh_hz: 60.0,
            scale: 1.0,
        }
    }

    fn pair() -> [Monitor; 2] {
        [monitor("A", 0.0, 1920.0, 1080.0), monitor("B", 1920.0, 1280.0, 1024.0)]
    }

    #[test]
    fn stays_on_the_same_monitor_when_it_changes() {
        let old = pair();
        // Resolução menor e, em consequência, o outro monitor muda de lugar.
        let new = [monitor("A", 0.0, 1280.0, 720.0), monitor("B", 1280.0, 1280.0, 1024.0)];
        assert_eq!(new_home(old[0].work, &old, &new), new[0].work);
        assert_eq!(new_home(old[1].work, &old, &new), new[1].work);
    }

    #[test]
    fn follows_a_taskbar_that_moved_to_the_top() {
        let old = pair();
        let mut new = pair();
        new[0].work = rect(0.0, 48.0, 1920.0, 1080.0);
        assert_eq!(new_home(old[0].work, &old, &new), new[0].work);
    }

    #[test]
    fn goes_to_the_nearest_monitor_when_its_own_is_gone() {
        let old = pair();
        let new = [monitor("A", 0.0, 1920.0, 1080.0)];
        assert_eq!(new_home(old[1].work, &old, &new), new[0].work);

        let new = [monitor("C", -1920.0, 1920.0, 1080.0), monitor("D", 4000.0, 1920.0, 1080.0)];
        assert_eq!(new_home(old[1].work, &old, &new), new[1].work);
    }

    #[test]
    fn nearest_prefers_the_rect_under_the_point() {
        let items = || pair().into_iter().enumerate().map(|(i, m)| (m.rect, i));
        assert_eq!(nearest([2000.0, 10.0], items()), Some(1));
        assert_eq!(nearest([-50.0, 10.0], items()), Some(0));
        assert_eq!(nearest([0.0, 0.0], std::iter::empty::<(Rect, ())>()), None);
    }

    #[test]
    fn reads_the_real_monitors() {
        // Numa máquina sem tela (CI) a lista pode vir vazia: nada a conferir.
        for m in enumerate() {
            assert!(!m.name.is_empty(), "{m:?}");
            assert!(m.rect.contains(m.work.left, m.work.top), "{m:?}");
            assert!(m.refresh_hz >= 24.0, "{m:?}");
        }
    }
}
