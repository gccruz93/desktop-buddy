//! Descobre quais monitores estão cobertos por um app em tela cheia (jogo,
//! vídeo, apresentação), para os buddies saírem da frente.
//!
//! As janelas são percorridas de cima para baixo. Em cada monitor, a primeira
//! janela de app que aparece decide: se ela cobre o monitor inteiro, é tela
//! cheia; se é uma janela comum, não é. Assim um vídeo em tela cheia num
//! monitor continua valendo mesmo com o foco em outro.

use crate::buddy::Rect;
use crate::windows::WindowInfo;

/// Janelas menores que isto (auxiliares, avisos) não contam como "app na frente".
const MIN_WIDTH: f32 = 200.0;
const MIN_HEIGHT: f32 = 150.0;

/// Marca os monitores decididos por esta janela. `None` = ainda sem resposta.
fn apply(window: &WindowInfo, monitors: &[Rect], covered: &mut [Option<bool>]) {
    let r = window.rect;
    let center = [(r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0];
    let big = r.right - r.left >= MIN_WIDTH && r.bottom - r.top >= MIN_HEIGHT;
    for (m, state) in monitors.iter().zip(covered) {
        if state.is_some() {
            continue;
        }
        let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        if covers && !window.maximized {
            *state = Some(true);
        } else if big && !window.floating && m.contains(center[0], center[1]) {
            *state = Some(false);
        }
    }
}

/// Para cada monitor, `true` se há um app em tela cheia na frente dele.
/// `windows` vem da frente para o fundo.
pub fn covered_monitors(windows: &[WindowInfo], monitors: &[Rect]) -> Vec<bool> {
    let mut covered = vec![None; monitors.len()];
    for window in windows {
        apply(window, monitors, &mut covered);
    }
    covered.into_iter().map(|c| c.unwrap_or(false)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect { left, top, right, bottom }
    }

    const MONITORS: [Rect; 2] = [rect(0.0, 0.0, 1920.0, 1080.0), rect(1920.0, 0.0, 3840.0, 1080.0)];

    fn window(rect: Rect) -> WindowInfo {
        WindowInfo { id: 0, rect, frame: rect, maximized: false, floating: false }
    }

    /// Janelas da frente para o fundo.
    fn covered(windows: &[WindowInfo]) -> Vec<bool> {
        covered_monitors(windows, &MONITORS)
    }

    #[test]
    fn only_the_covered_monitor() {
        assert_eq!(covered(&[window(MONITORS[0])]), [true, false]);
        assert_eq!(covered(&[window(MONITORS[1])]), [false, true]);
        assert_eq!(covered(&[window(rect(0.0, 0.0, 3840.0, 1080.0))]), [true, true]);
        assert_eq!(covered(&[]), [false, false]);
    }

    #[test]
    fn fullscreen_counts_even_with_a_window_on_the_other_monitor() {
        let other = window(rect(100.0, 100.0, 900.0, 700.0));
        assert_eq!(covered(&[other, window(MONITORS[1])]), [false, true]);
    }

    #[test]
    fn a_normal_window_in_front_brings_the_buddies_back() {
        let front = window(rect(100.0, 100.0, 900.0, 700.0));
        assert_eq!(covered(&[front, window(MONITORS[0])]), [false, false]);
    }

    #[test]
    fn maximized_windows_are_not_fullscreen() {
        // Com barra de tarefas, e num monitor sem ela.
        for bottom in [1048.0, 1088.0] {
            let w = WindowInfo { maximized: true, ..window(rect(-8.0, -8.0, 1928.0, bottom)) };
            assert_eq!(covered(&[w, window(MONITORS[0])]), [false, false]);
        }
    }

    #[test]
    fn popups_over_a_fullscreen_app_are_ignored() {
        let floating = WindowInfo { floating: true, ..window(rect(100.0, 100.0, 900.0, 700.0)) };
        let tiny = window(rect(10.0, 10.0, 60.0, 40.0));
        assert_eq!(covered(&[floating, tiny, window(MONITORS[0])]), [true, false]);
    }
}
