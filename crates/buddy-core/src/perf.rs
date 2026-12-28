//! Medição (`--bench`): quanto cada parte do app gasta de CPU.
//!
//! Conta ciclos da thread principal, e não tempo de relógio: esperar a GPU ou
//! ser interrompido por outro programa não entra na conta. O que o processo
//! gasta fora das partes (driver, loop de eventos) aparece como "resto".
//! Desligada, cada chamada custa só um `if`. Ver `scripts/measure.ps1`.

use std::time::Instant;

use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread};
use windows_sys::Win32::System::WindowsProgramming::{QueryProcessCycleTime, QueryThreadCycleTime};

#[derive(Clone, Copy)]
pub enum Part {
    /// Monitores ligados.
    Checks,
    /// Leitura das janelas dos outros programas.
    Windows,
    /// Buddies, mouse e montagem da cena.
    Simulation,
    Render,
}

const NAMES: [&str; 4] = ["monitores", "janelas", "simulacao", "desenho"];

struct Running {
    since: Instant,
    process_start: u64,
    /// Onde a parte atual começou.
    mark: u64,
    spent: [u64; NAMES.len()],
    ticks: u32,
}

#[derive(Default)]
pub struct Perf(Option<Running>);

impl Perf {
    pub fn start() -> Self {
        Self(Some(Running {
            since: Instant::now(),
            process_start: process_cycles(),
            mark: thread_cycles(),
            spent: [0; NAMES.len()],
            ticks: 0,
        }))
    }

    /// Começo de um passo do loop.
    pub fn begin(&mut self) {
        if let Some(r) = &mut self.0 {
            r.mark = thread_cycles();
            r.ticks += 1;
        }
    }

    /// O que rodou desde a última marca foi `part`.
    pub fn end(&mut self, part: Part) {
        if let Some(r) = &mut self.0 {
            let now = thread_cycles();
            r.spent[part as usize] += now.saturating_sub(r.mark);
            r.mark = now;
        }
    }

    /// `nome=porcentagem` do gasto do processo, por parte.
    pub fn report(&self) -> String {
        let Some(r) = &self.0 else { return String::new() };
        let total = process_cycles().saturating_sub(r.process_start).max(1);
        let secs = r.since.elapsed().as_secs_f32();
        let share = |cycles: u64| cycles as f64 * 100.0 / total as f64;
        let parts: Vec<String> =
            NAMES.iter().zip(r.spent).map(|(name, cycles)| format!("{name}={:.1}", share(cycles))).collect();
        let rest = share(total.saturating_sub(r.spent.iter().sum()));
        format!("passos={:.1} {} resto={rest:.1}", r.ticks as f32 / secs, parts.join(" "))
    }
}

fn thread_cycles() -> u64 {
    let mut cycles = 0;
    // SAFETY: pseudo-handle da própria thread e ponteiro para variável local.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

fn process_cycles() -> u64 {
    let mut cycles = 0;
    // SAFETY: pseudo-handle do próprio processo e ponteiro para variável local.
    unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut cycles) };
    cycles
}
