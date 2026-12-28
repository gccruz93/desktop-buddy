//! O que se escreve na tela ao lado dos buddies: o nome, a barra de vida e o que
//! eles dizem.

use std::ptr;

use image::{Rgba, RgbaImage};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FW_BOLD, FW_NORMAL, GdiFlush, OUT_DEFAULT_PRECIS, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};

use crate::theme::Speech;

const INK: [u8; 3] = [255, 255, 255];
const EDGE: [u8; 3] = [20, 20, 28];
/// Lado máximo, em pixels.
const MAX_SIDE: i32 = 2000;

/// Quanto cada pixel é coberto pelo texto, desenhado pelo Windows, com
/// `margin` pixels de sobra em volta. Com `wrap`, em letra normal, no meio e em
/// linhas de até tantos pixels; sem ele, em negrito e numa linha só.
fn coverage(text: &str, face: &str, height: i32, margin: i32, wrap: Option<i32>) -> Option<(i32, i32, Vec<u8>)> {
    let text: Vec<u16> = text.encode_utf16().collect();
    let (weight, flags) = if wrap.is_some() { (FW_NORMAL, DT_WORDBREAK | DT_CENTER) } else { (FW_BOLD, DT_SINGLELINE) };
    let flags = flags | DT_NOPREFIX;
    let face: Vec<u16> = face.encode_utf16().chain([0]).collect();
    // SAFETY: todos os ponteiros valem durante as chamadas. A fonte e o bitmap
    // saem do contexto antes de serem apagados, e os pixels são copiados
    // antes de o bitmap ir embora.
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let font = CreateFontW(
            -height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            OUT_DEFAULT_PRECIS.into(),
            CLIP_DEFAULT_PRECIS.into(),
            ANTIALIASED_QUALITY.into(),
            0,
            face.as_ptr(),
        );
        let old_font = SelectObject(dc, font);
        let mut area = RECT { left: 0, top: 0, right: wrap.unwrap_or(0), bottom: 0 };
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, flags | DT_CALCRECT);
        let (inner_w, inner_h) = (area.right.clamp(1, MAX_SIDE), area.bottom.clamp(1, MAX_SIDE));
        let (w, h) = (inner_w + 2 * margin, inner_h + 2 * margin);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // de cima para baixo
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            ..std::mem::zeroed()
        };
        let mut bits = ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        let mut out = None;
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF);
            let mut area = RECT { left: margin, top: margin, right: margin + inner_w, bottom: margin + inner_h };
            DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, flags);
            GdiFlush();
            // Texto branco no preto: qualquer canal diz a cobertura.
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
            out = Some((w, h, pixels.iter().skip(1).step_by(4).copied().collect()));
            SelectObject(dc, old);
        }
        DeleteObject(bitmap);
        SelectObject(dc, old_font);
        DeleteObject(font);
        DeleteDC(dc);
        out
    }
}

/// `text` em branco com contorno escuro, para ler sobre qualquer fundo.
pub fn label(text: &str, face: &str, height: i32) -> RgbaImage {
    let edge = (height / 12).max(1);
    let Some((w, h, ink)) = coverage(text, face, height, edge, None) else { return RgbaImage::new(1, 1) };
    let at = |x: i32, y: i32| {
        if (0..w).contains(&x) && (0..h).contains(&y) { ink[(y * w + x) as usize] } else { 0 }
    };
    RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let around = (-edge..=edge).flat_map(|dy| (-edge..=edge).map(move |dx| (dx, dy)));
        let alpha = around.map(|(dx, dy)| at(x + dx, y + dy)).max().unwrap_or(0);
        let t = f32::from(at(x, y)) / 255.0;
        let [r, g, b] = std::array::from_fn(|i| (f32::from(EDGE[i]) * (1.0 - t) + f32::from(INK[i]) * t) as u8);
        Rgba([r, g, b, alpha])
    })
}

/// Uma fala: `text` em linhas de até `wrap` pixels, num quadro de cantos
/// redondos com as cores do app.
pub fn speech(text: &str, face: &str, height: i32, wrap: i32, colors: &Speech) -> RgbaImage {
    let margin = (height / 2).max(2);
    let Some((w, h, ink)) = coverage(text, face, height, margin, Some(wrap)) else { return RgbaImage::new(1, 1) };
    let (radius, line) = (margin as f32, (height as f32 / 12.0).round().max(1.0));
    RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        // Quanto este pixel está para dentro da borda do quadro.
        let away = |v: u32, side: i32| (radius - (v as f32 + 0.5).min(side as f32 - v as f32 - 0.5)).max(0.0);
        let depth = radius - away(x, w).hypot(away(y, h));
        let [r, g, b, a] = if depth < line { colors.line } else { colors.fill };
        let text = f32::from(ink[(y as i32 * w + x as i32) as usize]) / 255.0;
        let back = f32::from(a) / 255.0 * (depth + 0.5).clamp(0.0, 1.0) * (1.0 - text);
        let alpha = text + back;
        let mix = |ink: u8, back_color: u8| {
            ((f32::from(ink) * text + f32::from(back_color) * back) / alpha.max(0.001)).round() as u8
        };
        let [ir, ig, ib] = colors.ink;
        Rgba([mix(ir, r), mix(ig, g), mix(ib, b), (alpha * 255.0).round() as u8])
    })
}

/// Em quantos passos a barra de vida enche.
pub const HEALTH_STEPS: u32 = 20;

/// A barra de vida com `filled` passos cheios: verde, e vermelha no fim.
pub fn health_bar(filled: u32) -> RgbaImage {
    let color = if filled * 4 > HEALTH_STEPS { [16, 239, 33] } else { [239, 41, 41] };
    RgbaImage::from_fn(HEALTH_STEPS * 2 + 2, 5, |x, y| {
        let border = x == 0 || y == 0 || x == HEALTH_STEPS * 2 + 1 || y == 4;
        let [r, g, b] = match (border, x <= filled * 2) {
            (true, _) => [16, 24, 156],
            (_, true) => color,
            _ => [66, 66, 66],
        };
        Rgba([r, g, b, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_white_with_a_dark_edge() {
        let small = label("Poring", "Tahoma", 13);
        let big = label("Poring", "Tahoma", 26);
        assert!(big.width() > small.width() * 3 / 2 && small.height() >= 13, "{:?}", small.dimensions());
        let count = |test: fn(&Rgba<u8>) -> bool| big.pixels().filter(|p| test(p)).count();
        assert!(count(|p| p[3] > 200 && p[0] > 200) > 50);
        assert!(count(|p| p[3] > 200 && p[0] < 60) > 50);
        assert!(count(|p| p[3] == 0) > 50);
    }

    #[test]
    fn a_speech_wraps_and_keeps_its_colors() {
        let colors = Speech { ink: [255, 0, 0], fill: [0, 0, 0, 128], line: [0, 0, 255, 255] };
        let of = |text| speech(text, "Tahoma", 12, 150, &colors);
        let (short, long) = (of("Oi"), of("O que o morcego disse para o outro? Você me parece Familiar."));
        assert!(short.width() < 60 && long.width() <= 150 + 12, "{:?}", long.dimensions());
        assert!(long.height() > short.height() * 2 && long.height() < 90, "{:?}", long.dimensions());
        let has = |test: fn(&Rgba<u8>) -> bool| long.pixels().filter(|p| test(p)).count() > 20;
        assert!(has(|p| p.0 == [0, 0, 0, 128]) && has(|p| p.0 == [0, 0, 255, 255]) && has(|p| p[0] > 200));
        assert_eq!(long.get_pixel(0, 0)[3], 0); // canto redondo
    }

    #[test]
    fn the_bar_empties() {
        let green = |filled| health_bar(filled).pixels().filter(|p| p[1] > 200).count();
        assert!(green(20) > green(10) && green(10) > green(6) && green(6) > 0);
        assert_eq!(green(0), 0);
    }
}
