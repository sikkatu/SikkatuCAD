// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! PNG writer, 5x7 bitmap font, text drawing and contact sheets (spec 7.2 /
//! 7.4). The PNG container is written by hand; only deflate comes from
//! `miniz_oxide`. The font is a table in this file (nothing is pulled in).
use miniz_oxide::deflate::compress_to_vec_zlib;

/// An RGB8 image, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, fill: [u8; 3]) -> Canvas {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h {
            rgb.extend_from_slice(&fill);
        }
        Canvas { w, h, rgb }
    }

    pub fn put(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 3;
        self.rgb[i..i + 3].copy_from_slice(&c);
    }

    /// Blend `c` over the pixel with weight `a` (0..=1).
    pub fn blend(&mut self, x: i64, y: i64, c: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 3;
        for k in 0..3 {
            let old = self.rgb[i + k] as f32;
            self.rgb[i + k] = (old + (c[k] as f32 - old) * a).round().clamp(0.0, 255.0) as u8;
        }
    }

    pub fn fill_rect(&mut self, x: i64, y: i64, w: i64, h: i64, c: [u8; 3], alpha: f32) {
        for yy in y.max(0)..(y + h).min(self.h as i64) {
            for xx in x.max(0)..(x + w).min(self.w as i64) {
                if alpha >= 1.0 {
                    self.put(xx, yy, c);
                } else {
                    self.blend(xx, yy, c, alpha);
                }
            }
        }
    }

    /// Copy `src` with its top-left corner at `(x, y)`.
    pub fn blit(&mut self, src: &Canvas, x: i64, y: i64) {
        for sy in 0..src.h as i64 {
            let dy = y + sy;
            if dy < 0 || dy >= self.h as i64 {
                continue;
            }
            for sx in 0..src.w as i64 {
                let dx = x + sx;
                if dx < 0 || dx >= self.w as i64 {
                    continue;
                }
                let si = (sy as usize * src.w + sx as usize) * 3;
                let di = (dy as usize * self.w + dx as usize) * 3;
                self.rgb[di..di + 3].copy_from_slice(&src.rgb[si..si + 3]);
            }
        }
    }

    pub fn to_png(&self) -> Vec<u8> {
        encode_png_rgb(self.w, self.h, &self.rgb)
    }
}

// ------------------------------------------------------------------- PNG

fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, slot) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        t
    });
    let mut c = 0xFFFF_FFFFu32;
    for b in bytes {
        c = t[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Encode RGB8 (3 bytes per pixel, top row first) as a PNG. Each row uses the
/// filter (none / sub / up) with the smallest sum of absolute values.
pub fn encode_png_rgb(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    assert_eq!(rgb.len(), w * h * 3, "rgb buffer does not match {w}x{h}");
    let stride = w * 3;
    let mut raw = Vec::with_capacity((stride + 1) * h);
    let zero = vec![0u8; stride];
    let (mut sub, mut up) = (vec![0u8; stride], vec![0u8; stride]);
    for y in 0..h {
        let row = &rgb[y * stride..(y + 1) * stride];
        let prev = if y == 0 { &zero[..] } else { &rgb[(y - 1) * stride..y * stride] };
        for i in 0..stride {
            let left = if i >= 3 { row[i - 3] } else { 0 };
            sub[i] = row[i].wrapping_sub(left);
            up[i] = row[i].wrapping_sub(prev[i]);
        }
        let cost = |v: &[u8]| v.iter().map(|b| (*b as i8).unsigned_abs() as u64).sum::<u64>();
        let (c0, c1, c2) = (cost(row), cost(&sub), cost(&up));
        if c0 <= c1 && c0 <= c2 {
            raw.push(0);
            raw.extend_from_slice(row);
        } else if c1 <= c2 {
            raw.push(1);
            raw.extend_from_slice(&sub);
        } else {
            raw.push(2);
            raw.extend_from_slice(&up);
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8 bit, RGB, deflate, filter 0, no interlace
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &compress_to_vec_zlib(&raw, 6));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Read back a PNG written by [`encode_png_rgb`] (RGB8, not interlaced,
/// filters none / sub / up). For tests, `cadtool` and checks of the agent's
/// pictures; it is not a general PNG reader.
pub fn decode_png_rgb(png: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    if png.len() < 8 || png[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Err("not a PNG (bad signature)".into());
    }
    let mut pos = 8;
    let (mut w, mut h) = (0usize, 0usize);
    let mut idat = Vec::new();
    let mut seen_iend = false;
    while pos + 12 <= png.len() {
        let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
        if pos + 12 + len > png.len() {
            return Err("truncated chunk".into());
        }
        let kind = &png[pos + 4..pos + 8];
        let data = &png[pos + 8..pos + 8 + len];
        let crc = u32::from_be_bytes(png[pos + 8 + len..pos + 12 + len].try_into().unwrap());
        if crc != crc32(&png[pos + 4..pos + 8 + len]) {
            return Err(format!("bad CRC in chunk {}", String::from_utf8_lossy(kind)));
        }
        match kind {
            b"IHDR" => {
                if len != 13 || data[8..] != [8, 2, 0, 0, 0] {
                    return Err("only 8-bit RGB, non-interlaced PNG is supported".into());
                }
                w = u32::from_be_bytes(data[0..4].try_into().unwrap()) as usize;
                h = u32::from_be_bytes(data[4..8].try_into().unwrap()) as usize;
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => seen_iend = true,
            _ => {}
        }
        pos += 12 + len;
    }
    if !seen_iend || w == 0 || h == 0 {
        return Err("missing IHDR or IEND".into());
    }
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).map_err(|e| format!("inflate: {e:?}"))?;
    let stride = w * 3;
    if raw.len() != (stride + 1) * h {
        return Err("pixel data has the wrong size".into());
    }
    let mut out = vec![0u8; stride * h];
    for y in 0..h {
        let f = raw[y * (stride + 1)];
        for i in 0..stride {
            let v = raw[y * (stride + 1) + 1 + i];
            let left = if i >= 3 { out[y * stride + i - 3] } else { 0 };
            let up = if y > 0 { out[(y - 1) * stride + i] } else { 0 };
            out[y * stride + i] = match f {
                0 => v,
                1 => v.wrapping_add(left),
                2 => v.wrapping_add(up),
                other => return Err(format!("filter {other} is not produced by this encoder")),
            };
        }
    }
    Ok((w, h, out))
}

// ------------------------------------------------------------------ font

/// 5x7 glyphs for ASCII 0x20..=0x5F, one byte per row, bit 4 = leftmost pixel.
/// Lower case is drawn as upper case; anything else as `?`.
const GLYPHS: [[u8; 7]; 64] = [
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000], // (space)
    [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100], // !
    [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000], // "
    [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010], // #
    [0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100], // $
    [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011], // %
    [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101], // &
    [0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000], // apostrophe
    [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010], // (
    [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000], // )
    [0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000], // *
    [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000], // +
    [0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b00100, 0b01000], // ,
    [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000], // -
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100], // .
    [0b00000, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000], // /
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111], // 2
    [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110], // 5
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100], // 9
    [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000], // :
    [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b00100, 0b01000], // ;
    [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010], // <
    [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000], // =
    [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000], // >
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100], // ?
    [0b01110, 0b10001, 0b00001, 0b01101, 0b10101, 0b10101, 0b01110], // @
    [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001], // A
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110], // B
    [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110], // C
    [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100], // D
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111], // E
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000], // F
    [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111], // G
    [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001], // H
    [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // I
    [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100], // J
    [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001], // K
    [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111], // L
    [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001], // M
    [0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001], // N
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110], // O
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000], // P
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101], // Q
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001], // R
    [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110], // S
    [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100], // T
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110], // U
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100], // V
    [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010], // W
    [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001], // X
    [0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100], // Y
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111], // Z
    [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110], // [
    [0b00000, 0b10000, 0b01000, 0b00100, 0b00010, 0b00001, 0b00000], // backslash
    [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110], // ]
    [0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000], // ^
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111], // _
];

fn glyph(ch: char) -> &'static [u8; 7] {
    let c = ch.to_ascii_uppercase();
    let code = if (' '..='_').contains(&c) { c as usize } else { '?' as usize };
    &GLYPHS[code - 0x20]
}

/// Width in pixels of `text` at integer `scale` (one pixel gap per glyph, none at the end).
pub fn text_width(text: &str, scale: usize) -> usize {
    let n = text.chars().count();
    if n == 0 {
        0
    } else {
        (6 * n - 1) * scale
    }
}

pub fn text_height(scale: usize) -> usize {
    7 * scale
}

impl Canvas {
    /// Draw `text` with its top-left corner at `(x, y)`. `bg` paints a
    /// 2-pixel (scaled) padded rectangle behind the text first.
    pub fn draw_text(&mut self, x: i64, y: i64, text: &str, scale: usize, fg: [u8; 3], bg: Option<([u8; 3], f32)>) {
        let s = scale.max(1) as i64;
        if let Some((c, a)) = bg {
            let pad = 2 * s;
            self.fill_rect(
                x - pad,
                y - pad,
                text_width(text, scale) as i64 + 2 * pad,
                text_height(scale) as i64 + 2 * pad,
                c,
                a,
            );
        }
        let mut cx = x;
        for ch in text.chars() {
            let g = glyph(ch);
            for (row, bits) in g.iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.fill_rect(cx + col * s, y + row as i64 * s, s, s, fg, 1.0);
                    }
                }
            }
            cx += 6 * s;
        }
    }
}

// --------------------------------------------------------- contact sheet

/// Grid of equally sized frames, `cols` per row, each with its caption in the
/// top-left corner (spec 7.4). All frames must be `cell_w` x `cell_h`.
pub fn contact_sheet(frames: &[(String, Canvas)], cols: usize, cell_w: usize, cell_h: usize) -> Canvas {
    let cols = cols.clamp(1, frames.len().max(1));
    let rows = frames.len().div_ceil(cols).max(1);
    let gap = 4usize;
    let (w, h) = (cols * cell_w + (cols + 1) * gap, rows * cell_h + (rows + 1) * gap);
    let mut sheet = Canvas::new(w, h, [0x26, 0x28, 0x2d]);
    let scale = (cell_w / 160).max(2);
    for (i, (label, img)) in frames.iter().enumerate() {
        let (cx, cy) = (i % cols, i / cols);
        let (x, y) = ((gap + cx * (cell_w + gap)) as i64, (gap + cy * (cell_h + gap)) as i64);
        sheet.blit(img, x, y);
        let pad = 2 * scale as i64;
        sheet.draw_text(x + 2 * pad, y + 2 * pad, label, scale, [0xFF, 0xFF, 0xFF], Some(([0x10, 0x12, 0x16], 0.75)));
    }
    sheet
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_published_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn png_round_trips_pixels_exactly() {
        let (w, h) = (37, 23);
        let mut c = Canvas::new(w, h, [10, 20, 30]);
        for y in 0..h {
            for x in 0..w {
                c.put(x as i64, y as i64, [(x * 7) as u8, (y * 11) as u8, ((x ^ y) * 5) as u8]);
            }
        }
        let (w2, h2, px) = decode_png_rgb(&c.to_png()).unwrap();
        assert_eq!((w2, h2), (w, h));
        assert_eq!(px, c.rgb);
    }

    #[test]
    fn a_flat_image_compresses_to_almost_nothing() {
        let png = Canvas::new(1024, 768, [200, 210, 220]).to_png();
        assert!(png.len() < 6_000, "{} bytes", png.len());
    }

    #[test]
    fn text_has_the_documented_geometry_and_draws_pixels() {
        assert_eq!(text_width("", 2), 0);
        assert_eq!(text_width("A", 1), 5);
        assert_eq!(text_width("AB", 2), 22);
        let mut c = Canvas::new(40, 12, [0, 0, 0]);
        c.draw_text(1, 1, "Hi", 1, [255, 255, 255], None);
        let lit = c.rgb.chunks(3).filter(|p| p[0] == 255).count();
        // H = 17 lit cells, I = 11 lit cells in this font
        assert_eq!(lit, 17 + 11);
    }

    #[test]
    fn every_glyph_row_fits_five_bits_and_letters_are_not_blank() {
        for (i, g) in GLYPHS.iter().enumerate() {
            assert!(g.iter().all(|r| *r < 32), "glyph {i}");
        }
        for ch in ('A'..='Z').chain('0'..='9') {
            assert!(glyph(ch).iter().any(|r| *r != 0), "{ch} is blank");
        }
        assert_eq!(glyph('a'), glyph('A'), "lower case folds to upper case");
        assert_eq!(glyph('\u{0e01}'), glyph('?'), "non-ASCII shows as ?");
    }

    #[test]
    fn contact_sheet_places_frames_on_a_grid() {
        let frames: Vec<(String, Canvas)> = (0..9)
            .map(|i| (format!("f{i}"), Canvas::new(100, 80, [i as u8 * 20, 0, 0])))
            .collect();
        let s = contact_sheet(&frames, 3, 100, 80);
        assert_eq!((s.w, s.h), (3 * 100 + 4 * 4, 3 * 80 + 4 * 4));
        // pixel well inside frame 4 (row 1, col 1), away from its label
        let (x, y) = (4 + 1 * 104 + 90, 4 + 1 * 84 + 70);
        let i = (y * s.w + x) * 3;
        assert_eq!(s.rgb[i], 80);
    }
}
