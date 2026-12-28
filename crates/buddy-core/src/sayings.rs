//! O que os buddies dizem: frases do app, uma por linha. De vez em quando um
//! deles para e diz uma, num quadro com texto ([`crate::text::speech`]).

use rand::Rng;

/// De quanto em quanto tempo alguém fala, em segundos.
const EVERY: std::ops::RangeInclusive<f32> = 120.0..=300.0;
/// Na hora, mas ninguém pode: tenta de novo daqui a pouco.
const RETRY: f32 = 5.0;
/// Quanto a frase fica na tela: um tanto, e mais por letra.
const SECS: f32 = 2.5;
const SECS_PER_LETTER: f32 = 0.06;
const MAX_SECS: f32 = 12.0;
/// Letras de uma frase; o resto dela é cortado.
const MAX_LETTERS: usize = 300;

/// As frases de um app em cada idioma, uma por linha. Num idioma sem frases
/// (`""`), ninguém fala.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sayings {
    pub pt: &'static str,
    pub en: &'static str,
}

impl Sayings {
    pub const NONE: Self = Self { pt: "", en: "" };
}

#[derive(Default)]
pub struct Talker {
    lines: Vec<String>,
    /// As que ainda não foram ditas, para nenhuma se repetir antes da hora.
    unsaid: Vec<usize>,
    wait: Option<f32>,
}

impl Talker {
    pub fn new(text: &str) -> Self {
        let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty());
        Self { lines: lines.map(|l| l.chars().take(MAX_LETTERS).collect()).collect(), ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn line(&self, index: usize) -> &str {
        self.lines.get(index).map_or("", String::as_str)
    }

    /// Chegou a hora de alguém falar?
    pub fn tick(&mut self, dt: f32, rng: &mut impl Rng) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        let wait = self.wait.get_or_insert_with(|| rng.random_range(EVERY));
        *wait -= dt;
        if *wait > 0.0 {
            return false;
        }
        self.wait = Some(RETRY);
        true
    }

    /// Uma frase ao acaso, e quanto tempo ela fica. A espera recomeça.
    pub fn pick(&mut self, rng: &mut impl Rng) -> (usize, f32) {
        if self.unsaid.is_empty() {
            self.unsaid = (0..self.lines.len()).collect();
        }
        self.wait = None;
        let index = self.unsaid.swap_remove(rng.random_range(0..self.unsaid.len()));
        let letters = self.line(index).chars().count() as f32;
        (index, (SECS + letters * SECS_PER_LETTER).min(MAX_SECS))
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;

    #[test]
    fn says_everything_before_repeating() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut talker = Talker::new("\u{feff}um\r\n\n  dois  \ntrês");
        assert_eq!([0, 1, 2, 3].map(|i| talker.line(i).to_owned()), ["um", "dois", "três", ""]);
        for _ in 0..3 {
            let mut said: Vec<usize> = (0..3).map(|_| talker.pick(&mut rng).0).collect();
            said.sort_unstable();
            assert_eq!(said, [0, 1, 2]);
        }
        let mut long = Talker::new(&"a".repeat(1000));
        assert_eq!((long.line(0).len(), long.pick(&mut rng).1), (MAX_LETTERS, MAX_SECS));
    }

    #[test]
    fn talks_now_and_then_and_never_without_lines() {
        let mut rng = StdRng::seed_from_u64(2);
        let mut talker = Talker::new("oi");
        let mut times = 0;
        for _ in 0..3600 {
            if talker.tick(1.0, &mut rng) {
                talker.pick(&mut rng);
                times += 1;
            }
        }
        assert!((12..=30).contains(&times), "{times}");
        // Ninguém podia: tenta logo de novo.
        while !talker.tick(1.0, &mut rng) {}
        assert!(!talker.tick(4.0, &mut rng) && talker.tick(1.5, &mut rng));
        assert!(!Talker::new(" \n").tick(1e6, &mut rng));
    }
}
