//! Text: fontdue rasterisation with a coverage cache per (font, size, char).
//! Glyphs blend onto whatever is already in the canvas, so one cached bitmap
//! serves every background colour.
//!
//! Glyphs start at thirds of a pixel. Rounding each one to a whole pixel
//! makes the gaps between letters uneven, which is tiring to read; the
//! coverage stays greyscale, so nothing gets colour fringes.

use crate::{Canvas, Rect};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub u8);

/// A glyph rasterised once, with its coverage at each sub-pixel start.
struct Glyph {
    xmin: i32,
    ymin: i32,
    /// One column wider than the glyph: room for the shift.
    w: usize,
    h: usize,
    /// `PHASES` bitmaps of `w` × `h`, one after the other, ready to blend.
    cov: Vec<u8>,
}

/// Horizontal starting points per pixel (fontdue rasterises three samples
/// per pixel, so a third is exact).
const PHASES: usize = 3;

/// The glyph's bitmaps when it starts 0, 1 and 2 thirds of a pixel to the
/// right: each pixel averages the three samples it covers, then `lut`.
fn phases(samples: &[u8], w: usize, h: usize, lut: &[u8; 256]) -> Vec<u8> {
    let out_w = w + 1;
    let mut out = Vec::with_capacity(out_w * h * PHASES);
    // A row of samples with room on both sides, so no index runs out.
    let mut row = vec![0u8; PHASES - 1 + (out_w + 1) * PHASES];
    for phase in 0..PHASES {
        for y in 0..h {
            row[PHASES - 1..][..w * PHASES].copy_from_slice(&samples[y * w * PHASES..][..w * PHASES]);
            let start = PHASES - 1 - phase;
            out.extend(row[start..].as_chunks::<PHASES>().0.iter().take(out_w).map(|s| {
                let sum: u32 = s.iter().map(|&v| v as u32).sum();
                lut[(sum / PHASES as u32) as usize]
            }));
        }
    }
    out
}

pub struct TextEngine {
    fonts: Vec<fontdue::Font>,
    cache: HashMap<(u8, u32, char), Glyph>,
    /// Advance widths, apart from the bitmaps: measuring rasterises nothing.
    advances: HashMap<(u8, u32, char), f32>,
    /// Coverage lookup: a boost so light text on dark backgrounds keeps
    /// its weight with linear blending (unboosted, it looks thin and grey).
    lut: [u8; 256],
    /// Every size is multiplied by this (the app's type scale).
    boost: f32,
    /// Number of strings truncated with an ellipsis since the last reset (for UI audits).
    ellipsis_count: usize,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    pub fn new() -> TextEngine {
        let mut lut = [0u8; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            *v = ((i as f32 / 255.0).powf(0.74) * 255.0).round() as u8;
        }
        TextEngine {
            fonts: Vec::new(),
            cache: HashMap::new(),
            advances: HashMap::new(),
            lut,
            boost: 1.0,
            ellipsis_count: 0,
        }
    }

    pub fn ellipsis_count(&self) -> usize {
        self.ellipsis_count
    }

    pub fn reset_ellipsis_count(&mut self) {
        self.ellipsis_count = 0;
    }

    /// Scales every text size: the whole type scale in one place.
    pub fn set_size_boost(&mut self, boost: f32) {
        self.boost = boost.clamp(0.5, 2.0);
        self.cache.clear();
        self.advances.clear();
    }

    /// Loads the first readable font among `paths`. Returns `None` when
    /// none of them can be read or parsed.
    pub fn load_first(&mut self, paths: &[&str]) -> Option<FontId> {
        for p in paths {
            if let Ok(bytes) = std::fs::read(p)
                && let Some(id) = self.load_bytes(bytes)
            {
                return Some(id);
            }
        }
        None
    }

    pub fn load_bytes(&mut self, bytes: Vec<u8>) -> Option<FontId> {
        Some(self.add(Self::parse(bytes)?))
    }

    /// Parses a font without an engine, so faces can load on worker threads.
    pub fn parse(bytes: Vec<u8>) -> Option<fontdue::Font> {
        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
    }

    pub fn add(&mut self, font: fontdue::Font) -> FontId {
        self.fonts.push(font);
        FontId((self.fonts.len() - 1) as u8)
    }

    /// `size` is in final pixels (the boost applied).
    fn glyph(&mut self, f: FontId, size: f32, c: char) -> &Glyph {
        let (fonts, lut) = (&self.fonts, &self.lut);
        self.cache.entry((f.0, (size * 64.0) as u32, c)).or_insert_with(|| {
            let (m, samples) = fonts[f.0 as usize].rasterize_subpixel(c, size);
            let cov = phases(&samples, m.width, m.height, lut);
            Glyph { xmin: m.xmin, ymin: m.ymin, w: m.width + 1, h: m.height, cov }
        })
    }

    fn advance(&mut self, f: FontId, size: f32, c: char) -> f32 {
        let size = size * self.boost;
        let fonts = &self.fonts;
        *self
            .advances
            .entry((f.0, (size * 64.0) as u32, c))
            .or_insert_with(|| fonts[f.0 as usize].metrics(c, size).advance_width)
    }

    pub fn ascent(&self, f: FontId, size: f32) -> f32 {
        let size = size * self.boost;
        self.fonts[f.0 as usize].horizontal_line_metrics(size).map_or(size * 0.8, |m| m.ascent)
    }

    pub fn measure(&mut self, f: FontId, size: f32, text: &str) -> f32 {
        text.chars().map(|c| self.advance(f, size, map_char(c))).sum()
    }

    /// Draws `text` with its baseline at `y`, clipped to `max_w` pixels
    /// (an ellipsis replaces the overflow). Returns the end x, which is the
    /// same whatever the canvas' clip lets through.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        cv: &mut Canvas,
        f: FontId,
        size: f32,
        x: f32,
        y: f32,
        text: &str,
        color: u32,
        max_w: f32,
    ) -> f32 {
        let full = self.measure(f, size, text);
        if full <= max_w {
            return self.draw_run(cv, f, size, x, y, text.chars(), color);
        }
        self.ellipsis_count += 1;
        let ell = self.advance(f, size, '…');
        let budget = max_w - ell;
        if budget <= 0.0 {
            return x;
        }
        let mut w = 0.0;
        let mut n = 0;
        for c in text.chars() {
            let a = self.advance(f, size, map_char(c));
            if w + a > budget {
                break;
            }
            w += a;
            n += 1;
        }
        let end = self.draw_run(cv, f, size, x, y, text.chars().take(n), color);
        self.draw_run(cv, f, size, end, y, "…".chars(), color)
    }

    /// Draws text centred vertically in `r`, left aligned with `pad`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_in(&mut self, cv: &mut Canvas, f: FontId, size: f32, r: Rect, pad: f32, text: &str, color: u32) -> f32 {
        let base = r.y as f32 + (r.h as f32 + self.ascent(f, size) * 0.72) / 2.0;
        self.draw(cv, f, size, r.x as f32 + pad, base.round(), text, color, r.w as f32 - 2.0 * pad)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_run(
        &mut self,
        cv: &mut Canvas,
        f: FontId,
        size: f32,
        x: f32,
        y: f32,
        chars: impl Iterator<Item = char>,
        color: u32,
    ) -> f32 {
        let mut pen = x;
        let clip = cv.clip();
        let px = size * self.boost;
        for c in chars {
            let c = map_char(c);
            let advance = self.advance(f, size, c);
            let at = (pen * PHASES as f32).round() as i32;
            pen += advance;
            let g = self.glyph(f, px, c);
            let gx = at.div_euclid(PHASES as i32) + g.xmin;
            let gy = y as i32 - g.h as i32 - g.ymin;
            // Glyphs outside the clip draw nothing but still move the pen:
            // the end returned must not depend on what is being repainted.
            let r = Rect::new(gx, gy, g.w as i32, g.h as i32);
            if r.intersect(clip).is_empty() {
                continue;
            }
            let size = g.w * g.h;
            let phase = at.rem_euclid(PHASES as i32) as usize;
            cv.blend_mask(r, &g.cov[phase * size..][..size], color);
        }
        pen
    }
}

#[inline]
fn map_char(c: char) -> char {
    match c {
        '\t' => ' ',
        c if c.is_control() => '\u{FFFD}',
        c => c,
    }
}
