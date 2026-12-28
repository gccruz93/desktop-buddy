//! O que se sabe do computador (extra `system`): bateria fraca, processador
//! ocupado e o modo Não Perturbe.

use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::GetSystemTimes;

const CHECK: Duration = Duration::from_secs(2);
/// Bateria fraca: até esta porcentagem, fora da tomada.
const LOW_BATTERY: u8 = 20;
/// Processador ocupado a partir de `HOT`, por `HOT_CHECKS` leituras seguidas;
/// só deixa de estar abaixo de `COOL`.
const HOT: f32 = 0.85;
const COOL: f32 = 0.6;
const HOT_CHECKS: u32 = 3;

#[derive(Default)]
pub struct Computer {
    next_check: Option<Instant>,
    /// Tempo parado e total do processador na última leitura.
    times: Option<(u64, u64)>,
    heat: Heat,
    low_battery: bool,
    quiet: bool,
}

#[derive(Default)]
struct Heat {
    busy_checks: u32,
    hot: bool,
}

impl Heat {
    fn read(&mut self, load: f32) {
        self.busy_checks = if load >= HOT { self.busy_checks + 1 } else { 0 };
        self.hot = if self.hot { load >= COOL } else { self.busy_checks >= HOT_CHECKS };
    }
}

impl Computer {
    /// Lê tudo de novo, se for a hora.
    pub fn check(&mut self, now: Instant) {
        if self.next_check.is_some_and(|t| now < t) {
            return;
        }
        self.next_check = Some(now + CHECK);
        self.low_battery = power().is_some_and(|p| is_low(&p));
        self.quiet = quiet_mode();
        let times = cpu_times();
        if let (Some((idle, total)), Some((old_idle, old_total))) = (times, self.times)
            && total > old_total
        {
            let load = 1.0 - idle.saturating_sub(old_idle) as f32 / (total - old_total) as f32;
            self.heat.read(load);
        }
        self.times = times;
    }

    pub fn low_battery(&self) -> bool {
        self.low_battery
    }

    pub fn busy(&self) -> bool {
        self.heat.hot
    }

    /// Não Perturbe ligado.
    pub fn quiet(&self) -> bool {
        self.quiet
    }
}

fn power() -> Option<SYSTEM_POWER_STATUS> {
    // SAFETY: a função só preenche a estrutura passada.
    unsafe {
        let mut status = std::mem::zeroed();
        (GetSystemPowerStatus(&mut status) != 0).then_some(status)
    }
}

fn is_low(p: &SYSTEM_POWER_STATUS) -> bool {
    // 128 = sem bateria; carga 255 = desconhecida.
    p.ACLineStatus == 0 && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= LOW_BATTERY
}

/// Tempo parado e total, somando todos os núcleos.
fn cpu_times() -> Option<(u64, u64)> {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: a função só preenche as três variáveis locais.
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // O tempo do kernel já inclui o parado.
    ok.then(|| (ticks(idle), ticks(kernel) + ticks(user)))
}

/// O Windows não tem uma função pública para isto. Esta é a que o próprio
/// Explorer usa; se um dia sumir, conta como desligado.
fn quiet_mode() -> bool {
    /// `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`: 0 = desligado, 1 = só
    /// prioridades, 2 = só alarmes. O 2 é também o que o Windows liga sozinho
    /// com um app em tela cheia; disso cuida o `fullscreen`, monitor a monitor.
    const QUIET_HOURS: u64 = 0x0D83_063E_A3BF_1C75;
    const PRIORITY_ONLY: u32 = 1;
    type Query = unsafe extern "system" fn(
        *const u64,
        *const core::ffi::c_void,
        *const core::ffi::c_void,
        *mut u32,
        *mut u32,
        *mut u32,
    ) -> i32;
    let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
    // SAFETY: a ntdll está sempre carregada; a assinatura é a da função, e ela
    // escreve no máximo `size` bytes em `value`.
    unsafe {
        let module = GetModuleHandleW(ntdll.as_ptr());
        let Some(f) = GetProcAddress(module, c"NtQueryWnfStateData".as_ptr().cast()) else { return false };
        let query: Query = std::mem::transmute(f);
        let (mut stamp, mut value, mut size) = (0, 0u32, 4);
        let status = query(&QUIET_HOURS, ptr::null(), ptr::null(), &mut stamp, &mut value, &mut size);
        status == 0 && size == 4 && value == PRIORITY_ONLY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_discharging_low_battery_counts() {
        let p = |ac, flag, percent| SYSTEM_POWER_STATUS {
            ACLineStatus: ac,
            BatteryFlag: flag,
            BatteryLifePercent: percent,
            SystemStatusFlag: 0,
            BatteryLifeTime: 0,
            BatteryFullLifeTime: 0,
        };
        assert!(is_low(&p(0, 2, 15)));
        assert!(!is_low(&p(1, 2, 15))); // na tomada
        assert!(!is_low(&p(0, 1, 80)));
        assert!(!is_low(&p(0, 128, 0))); // computador de mesa
        assert!(!is_low(&p(0, 0, 255)));
    }

    #[test]
    fn a_short_peak_does_not_heat_and_cooling_takes_a_real_drop() {
        let mut h = Heat::default();
        let mut read = |loads: &[f32]| {
            loads.iter().for_each(|&l| h.read(l));
            h.hot
        };
        assert!(!read(&[0.99, 0.99, 0.3, 0.99, 0.99]));
        assert!(read(&[0.9]));
        assert!(read(&[0.7, 0.65]));
        assert!(!read(&[0.4]));
    }

    #[test]
    fn this_computer_can_be_read() {
        assert!(power().is_some());
        let (idle, total) = cpu_times().unwrap();
        assert!(idle > 0 && total > idle);
        let mut c = Computer::default();
        c.check(Instant::now());
        assert!(!c.busy()); // uma leitura só não diz nada
    }
}
