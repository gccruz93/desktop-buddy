//! Bordas de cima das janelas de outros programas, onde os buddies sobem.
//!
//! Das janelas lidas ([`crate::windows`]), da frente para o fundo, saem os
//! trechos de cada borda que não estão cobertos.
//! Janela que fechou, minimizou ou foi coberta deixa de aparecer na leitura
//! seguinte, e quem estava nela cai. Se ela é arrastada, ele vai junto
//! ([`carry`]).

use crate::buddy::Rect;
use crate::windows::WindowInfo;

/// Janelas menores que isto não servem de chão (mas ainda cobrem as de trás).
const MIN_WIDTH: f32 = 120.0;
const MIN_HEIGHT: f32 = 60.0;
/// Trechos visíveis mais curtos que isto não contam.
const MIN_SEGMENT: f32 = 24.0;

/// Trecho visível da borda de cima de uma janela, em pixels da tela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ledge {
    /// Identifica a janela entre leituras.
    pub window: usize,
    /// Canto superior esquerdo da janela: se mudar, ela se moveu.
    pub origin: [f32; 2],
    pub left: f32,
    pub right: f32,
}

impl Ledge {
    /// Altura da borda na tela.
    pub fn top(&self) -> f32 {
        self.origin[1]
    }
}

/// Bordas visíveis. `windows` vem da frente para o fundo.
pub fn visible(windows: &[WindowInfo]) -> Vec<Ledge> {
    let mut ledges = Vec::new();
    for (i, w) in windows.iter().enumerate() {
        let r = w.frame;
        // Maximizada não vira chão: o buddy ficaria fora da tela.
        if w.maximized || r.width() < MIN_WIDTH || r.height() < MIN_HEIGHT {
            continue;
        }
        let mut parts = vec![(r.left, r.right)];
        for front in &windows[..i] {
            let f = front.frame;
            if f.top > r.top || f.bottom <= r.top {
                continue;
            }
            parts = parts
                .into_iter()
                .flat_map(|(a, b)| [(a, b.min(f.left)), (a.max(f.right), b)])
                .filter(|(a, b)| b > a)
                .collect();
        }
        ledges.extend(parts.into_iter().filter(|(a, b)| b - a >= MIN_SEGMENT).map(|(left, right)| Ledge {
            window: w.id,
            origin: [r.left, r.top],
            left,
            right,
        }));
    }
    ledges
}

/// Maior passo de uma janela, em pixels, entre duas leituras em que os buddies
/// ainda se seguram nela. Mais que isso ela "saltou" (ex.: encaixada num canto
/// da tela), e quem estava em cima cai.
const MAX_CARRY: f32 = 300.0;

/// Quanto quem está em cima de uma janela se move quando ela passa de `old`
/// para `new`. `None` = ela saltou.
pub fn carry(old: Rect, new: Rect) -> Option<[f32; 2]> {
    // Redimensionada pela esquerda, a borda muda mas ninguém anda.
    let dx = if new.right == old.right { 0.0 } else { new.left - old.left };
    let dy = new.top - old.top;
    (dx.hypot(dy) <= MAX_CARRY).then_some([dx, dy])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: usize, left: f32, top: f32, right: f32, bottom: f32) -> WindowInfo {
        let rect = Rect { left, top, right, bottom };
        WindowInfo { id, rect, frame: rect, maximized: false, floating: false }
    }

    fn spans(windows: &[WindowInfo]) -> Vec<(usize, f32, f32)> {
        visible(windows).iter().map(|l| (l.window, l.left, l.right)).collect()
    }

    #[test]
    fn front_windows_cut_the_edges_behind_them() {
        let back = window(2, 100.0, 300.0, 900.0, 800.0);
        assert_eq!(spans(&[back]), [(2, 100.0, 900.0)]);
        // No meio: sobram as duas pontas.
        let middle = window(1, 400.0, 200.0, 600.0, 700.0);
        assert_eq!(spans(&[middle, back]), [(1, 400.0, 600.0), (2, 100.0, 400.0), (2, 600.0, 900.0)]);
        // Cobrindo tudo: nada de trás.
        let all = window(1, 0.0, 0.0, 1000.0, 900.0);
        assert_eq!(spans(&[all, back]), [(1, 0.0, 1000.0)]);
        // Uma janela mais abaixo não cobre a borda.
        let below = window(1, 0.0, 400.0, 1000.0, 900.0);
        assert_eq!(spans(&[below, back])[1], (2, 100.0, 900.0));
    }

    #[test]
    fn carries_with_the_window_but_not_when_it_resizes_or_jumps() {
        let old = window(1, 100.0, 300.0, 900.0, 800.0).frame;
        let to = |left, top, right, bottom| carry(old, Rect { left, top, right, bottom });
        assert_eq!(to(130.0, 280.0, 930.0, 780.0), Some([30.0, -20.0]));
        assert_eq!(to(50.0, 300.0, 900.0, 800.0), Some([0.0, 0.0]));
        assert_eq!(to(100.0, 250.0, 900.0, 800.0), Some([0.0, -50.0]));
        assert_eq!(to(100.0, 300.0, 700.0, 800.0), Some([0.0, 0.0]));
        assert_eq!(to(960.0, 0.0, 1920.0, 1040.0), None);
    }

    #[test]
    fn small_and_maximized_windows_only_cover() {
        let back = window(2, 100.0, 300.0, 900.0, 800.0);
        let max = WindowInfo { maximized: true, ..window(1, -8.0, -8.0, 1928.0, 1040.0) };
        assert!(spans(&[max, back]).is_empty());
        let tiny = window(1, 100.0, 280.0, 200.0, 320.0);
        assert_eq!(spans(&[tiny, back]), [(2, 200.0, 900.0)]);
    }
}
