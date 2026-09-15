//! Built-in bitmap font and text watermark rasterizer.
//!
//! Provides a zero-dependency, pure-Rust monospace glyph renderer
//! for stamping high-contrast text watermarks onto sovereign images.

use transcode::png::Image;

/// (character, 5 rows of 5-bit pixel masks)
type Glyph = (char, [u8; 5]);

const FONT: [Glyph; 95] = [
    (' ', [0, 0, 0, 0, 0]),
    ('!', [8, 8, 8, 0, 8]),
    ('"', [10, 10, 0, 0, 0]),
    ('#', [10, 31, 10, 31, 10]),
    ('$', [23, 26, 30, 25, 29]),
    ('%', [18, 19, 2, 25, 24]),
    ('&', [22, 25, 29, 23, 29]),
    ('\'', [8, 8, 0, 0, 0]),
    ('(', [4, 8, 16, 8, 4]),
    (')', [16, 8, 4, 8, 16]),
    ('*', [0, 10, 4, 10, 0]),
    ('+', [0, 4, 31, 4, 0]),
    (',', [0, 0, 0, 8, 16]),
    ('-', [0, 0, 31, 0, 0]),
    ('.', [0, 0, 0, 0, 8]),
    ('/', [2, 4, 8, 16, 32]),
    ('0', [14, 17, 19, 21, 14]),
    ('1', [8, 24, 8, 8, 28]),
    ('2', [14, 17, 6, 16, 31]),
    ('3', [14, 1, 6, 1, 14]),
    ('4', [2, 15, 18, 1, 1]),
    ('5', [31, 16, 14, 1, 14]),
    ('6', [12, 16, 30, 17, 14]),
    ('7', [31, 1, 2, 4, 8]),
    ('8', [14, 17, 14, 17, 14]),
    ('9', [14, 17, 15, 1, 14]),
    (':', [0, 8, 0, 8, 0]),
    (';', [0, 8, 0, 8, 16]),
    ('<', [4, 8, 16, 8, 4]),
    ('=', [0, 0, 31, 0, 0]),
    ('>', [16, 8, 4, 8, 16]),
    ('?', [14, 1, 6, 0, 8]),
    ('@', [14, 1, 29, 20, 14]),
    ('A', [14, 17, 31, 17, 17]),
    ('B', [30, 17, 30, 17, 30]),
    ('C', [14, 16, 16, 16, 14]),
    ('D', [30, 16, 16, 16, 30]),
    ('E', [31, 16, 30, 16, 31]),
    ('F', [31, 16, 30, 16, 16]),
    ('G', [14, 16, 23, 17, 14]),
    ('H', [17, 17, 31, 17, 17]),
    ('I', [8, 8, 8, 8, 8]),
    ('J', [7, 1, 1, 18, 24]),
    ('K', [17, 18, 28, 20, 17]),
    ('L', [16, 16, 16, 16, 31]),
    ('M', [17, 27, 21, 17, 17]),
    ('N', [17, 25, 21, 19, 17]),
    ('O', [14, 17, 17, 17, 14]),
    ('P', [30, 17, 30, 16, 16]),
    ('Q', [14, 17, 17, 21, 22]),
    ('R', [30, 17, 30, 18, 17]),
    ('S', [14, 16, 14, 1, 14]),
    ('T', [31, 8, 8, 8, 8]),
    ('U', [17, 17, 17, 17, 14]),
    ('V', [17, 17, 17, 10, 4]),
    ('W', [17, 17, 21, 27, 17]),
    ('X', [17, 10, 4, 10, 17]),
    ('Y', [17, 10, 4, 4, 4]),
    ('Z', [31, 2, 4, 8, 31]),
    ('[', [12, 8, 8, 8, 12]),
    ('\\', [32, 16, 8, 4, 2]),
    (']', [12, 4, 4, 4, 12]),
    ('^', [8, 20, 2, 0, 0]),
    ('_', [0, 0, 0, 0, 31]),
    ('`', [8, 4, 0, 0, 0]),
    ('a', [0, 0, 22, 25, 14]),
    ('b', [16, 16, 30, 17, 15]),
    ('c', [0, 0, 14, 16, 15]),
    ('d', [1, 1, 15, 17, 14]),
    ('e', [0, 0, 14, 16, 30]),
    ('f', [6, 8, 30, 8, 8]),
    ('g', [0, 0, 15, 17, 15]),
    ('h', [16, 16, 30, 17, 17]),
    ('i', [8, 0, 24, 8, 8]),
    ('j', [4, 0, 12, 4, 8]),
    ('k', [16, 16, 20, 26, 17]),
    ('l', [8, 8, 8, 8, 8]),
    ('m', [0, 0, 13, 27, 17]),
    ('n', [0, 0, 30, 17, 17]),
    ('o', [0, 0, 14, 17, 14]),
    ('p', [0, 0, 30, 17, 30]),
    ('q', [0, 0, 15, 17, 15]),
    ('r', [0, 0, 22, 24, 16]),
    ('s', [0, 0, 14, 4, 12]),
    ('t', [8, 8, 30, 8, 6]),
    ('u', [0, 0, 17, 17, 14]),
    ('v', [0, 0, 17, 17, 10]),
    ('w', [0, 0, 17, 21, 27]),
    ('x', [0, 0, 17, 10, 4]),
    ('y', [0, 0, 17, 17, 15]),
    ('z', [0, 0, 31, 4, 14]),
    ('{', [12, 8, 12, 8, 12]),
    ('|', [8, 8, 8, 8, 8]),
    ('}', [12, 4, 12, 4, 12]),
    ('~', [0, 0, 4, 10, 0]),
];

fn get_glyph(c: char) -> [u8; 5] {
    for (ch, rows) in &FONT {
        if *ch == c {
            return *rows;
        }
    }
    // Fallback for missing characters: question mark or space
    [0, 0, 0, 0, 0]
}

/// Render a text watermark into an RGBA8 Image buffer.
///
/// Each character is 5x5 pixels with 1px character spacing, scaled by `scale`.
/// Rendered in semi-transparent white (RGBA: 255, 255, 255, 220) with a 1px drop shadow
/// (RGBA: 0, 0, 0, 140) to guarantee high contrast across both light and dark imagery.
pub fn render_text_watermark(text: &str, scale: u32) -> Image {
    let scale = scale.max(1);
    let char_w = 6 * scale; // 5 glyph width + 1 spacing
    let char_h = 7 * scale; // 5 glyph height + 2 spacing / shadow margin
    let width = (text.len() as u32 * char_w).max(scale);
    let height = char_h;

    let mut pixels = vec![0u8; (width * height * 4) as usize];

    for (i, c) in text.chars().enumerate() {
        let glyph = get_glyph(c);
        let base_x = i as u32 * char_w;
        let base_y = scale;

        for row in 0..5u32 {
            let mask = glyph[row as usize];
            for col in 0..5u32 {
                let bit_set = (mask & (1 << (4 - col))) != 0;
                if bit_set {
                    // Draw drop shadow first (offset by 1*scale down and right)
                    let shadow_x = base_x + (col + 1) * scale;
                    let shadow_y = base_y + (row + 1) * scale;
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = shadow_x + sx;
                            let py = shadow_y + sy;
                            if px < width && py < height {
                                let idx = ((py * width + px) * 4) as usize;
                                pixels[idx] = 0;
                                pixels[idx + 1] = 0;
                                pixels[idx + 2] = 0;
                                pixels[idx + 3] = 140;
                            }
                        }
                    }

                    // Draw foreground glyph in white
                    let fg_x = base_x + col * scale;
                    let fg_y = base_y + row * scale;
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = fg_x + sx;
                            let py = fg_y + sy;
                            if px < width && py < height {
                                let idx = ((py * width + px) * 4) as usize;
                                pixels[idx] = 255;
                                pixels[idx + 1] = 255;
                                pixels[idx + 2] = 255;
                                pixels[idx + 3] = 220;
                            }
                        }
                    }
                }
            }
        }
    }

    Image {
        width,
        height,
        pixels,
    }
}
