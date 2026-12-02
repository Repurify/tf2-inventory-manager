//! Minimal VTF decoder — enough for TF2 backpack icons.
//!
//! Supports the formats those actually ship in: DXT1 (13), DXT5 (15), BGRA8888 (12),
//! BGR888 (3), ABGR8888 (1), RGBA8888 (0).
//!
//! VTF layout notes that matter:
//!   * header size is at 0x0C, width 0x10, height 0x12
//!   * imageFormat is at **0x34** (not 0x30 — VectorAligned pads the struct)
//!   * mips are stored smallest → largest, so mip0 is the *last* mip0_size bytes

use anyhow::{bail, Result};

pub const FORMAT_RGBA8888: i32 = 0;
pub const FORMAT_ABGR8888: i32 = 1;
pub const FORMAT_RGB888: i32 = 2;
pub const FORMAT_BGR888: i32 = 3;
pub const FORMAT_BGRA8888: i32 = 12;
pub const FORMAT_DXT1: i32 = 13;
pub const FORMAT_DXT5: i32 = 15;

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA8, top-down
    pub rgba: Vec<u8>,
}

fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn u16_at(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

pub fn decode(data: &[u8]) -> Result<Image> {
    if data.len() < 0x40 || &data[0..4] != b"VTF\0" {
        bail!("not a VTF file");
    }
    let width = u16_at(data, 0x10) as u32;
    let height = u16_at(data, 0x12) as u32;
    let format = u32_at(data, 0x34) as i32;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        bail!("implausible VTF dimensions {width}x{height}");
    }

    // blocks, not pixels: DXT works in 4x4 blocks
    let bw = width.div_ceil(4) as usize;
    let bh = height.div_ceil(4) as usize;
    let mip0_size = match format {
        FORMAT_DXT1 => bw * bh * 8,
        FORMAT_DXT5 => bw * bh * 16,
        FORMAT_BGRA8888 | FORMAT_RGBA8888 | FORMAT_ABGR8888 => (width * height * 4) as usize,
        FORMAT_BGR888 | FORMAT_RGB888 => (width * height * 3) as usize,
        other => bail!("unsupported VTF format {other}"),
    };
    if data.len() < mip0_size {
        bail!("VTF truncated: {} bytes, need {mip0_size}", data.len());
    }
    let mip = &data[data.len() - mip0_size..];

    let rgba = match format {
        FORMAT_DXT1 => dxt_decode(mip, width, height, false),
        FORMAT_DXT5 => dxt_decode(mip, width, height, true),
        FORMAT_BGRA8888 => bgra_to_rgba(mip, width, height, true),
        FORMAT_ABGR8888 => abgr_to_rgba(mip, width, height),
        FORMAT_RGBA8888 => mip.to_vec(),
        FORMAT_BGR888 => bgra_to_rgba(mip, width, height, false),
        FORMAT_RGB888 => rgb_to_rgba(mip, width, height),
        _ => unreachable!(),
    };

    Ok(Image { width, height, rgba })
}

fn bgra_to_rgba(src: &[u8], w: u32, h: u32, has_alpha: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for px in src.chunks_exact(if has_alpha { 4 } else { 3 }) {
        out.extend_from_slice(&[px[2], px[1], px[0], if has_alpha { px[3] } else { 255 }]);
    }
    out
}

fn rgb_to_rgba(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for px in src.chunks_exact(3) {
        out.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    out
}

fn abgr_to_rgba(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for px in src.chunks_exact(4) {
        out.extend_from_slice(&[px[3], px[2], px[1], px[0]]);
    }
    out
}

fn rgb565(v: u16) -> (u8, u8, u8) {
    let r = ((v >> 11) & 0x1f) as u32;
    let g = ((v >> 5) & 0x3f) as u32;
    let b = (v & 0x1f) as u32;
    (
        ((r * 255 + 15) / 31) as u8,
        ((g * 255 + 31) / 63) as u8,
        ((b * 255 + 15) / 31) as u8,
    )
}

/// Decode DXT1 or DXT5 into RGBA8.
fn dxt_decode(src: &[u8], width: u32, height: u32, alpha: bool) -> Vec<u8> {
    let bw = width.div_ceil(4) as usize;
    let bh = height.div_ceil(4) as usize;
    let block_size = if alpha { 16 } else { 8 };
    let mut out = vec![255u8; (width * height * 4) as usize];

    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * block_size;
            if off + block_size > src.len() {
                continue;
            }
            let block = &src[off..off + block_size];

            let mut alphas = [255u8; 16];
            let colour = if alpha {
                // 8 bytes alpha: a0, a1, 48-bit indices
                let a0 = block[0] as u32;
                let a1 = block[1] as u32;
                let mut bits = 0u64;
                for i in 0..6 {
                    bits |= (block[2 + i] as u64) << (8 * i);
                }
                let mut table = [0u8; 8];
                table[0] = a0 as u8;
                table[1] = a1 as u8;
                if a0 > a1 {
                    for i in 1..7 {
                        table[i + 1] = (((7 - i as u32) * a0 + (i as u32) * a1) / 7) as u8;
                    }
                } else {
                    for i in 1..5 {
                        table[i + 1] = (((5 - i as u32) * a0 + (i as u32) * a1) / 5) as u8;
                    }
                    table[6] = 0;
                    table[7] = 255;
                }
                for i in 0..16 {
                    alphas[i] = table[((bits >> (3 * i)) & 0x7) as usize];
                }
                &block[8..16]
            } else {
                block
            };

            let c0 = u16_at(colour, 0);
            let c1 = u16_at(colour, 2);
            let (r0, g0, b0) = rgb565(c0);
            let (r1, g1, b1) = rgb565(c1);
            let mut palette = [[0u8; 4]; 4];
            palette[0] = [r0, g0, b0, 255];
            palette[1] = [r1, g1, b1, 255];
            if c0 > c1 || alpha {
                palette[2] = [
                    ((2 * r0 as u16 + r1 as u16) / 3) as u8,
                    ((2 * g0 as u16 + g1 as u16) / 3) as u8,
                    ((2 * b0 as u16 + b1 as u16) / 3) as u8,
                    255,
                ];
                palette[3] = [
                    ((r0 as u16 + 2 * r1 as u16) / 3) as u8,
                    ((g0 as u16 + 2 * g1 as u16) / 3) as u8,
                    ((b0 as u16 + 2 * b1 as u16) / 3) as u8,
                    255,
                ];
            } else {
                palette[2] = [
                    ((r0 as u16 + r1 as u16) / 2) as u8,
                    ((g0 as u16 + g1 as u16) / 2) as u8,
                    ((b0 as u16 + b1 as u16) / 2) as u8,
                    255,
                ];
                palette[3] = [0, 0, 0, 0];
            }

            let bits = u32_at(colour, 4);
            for py in 0..4usize {
                for px in 0..4usize {
                    let x = bx * 4 + px;
                    let y = by * 4 + py;
                    if x >= width as usize || y >= height as usize {
                        continue;
                    }
                    let idx = py * 4 + px;
                    let ci = ((bits >> (2 * idx)) & 0x3) as usize;
                    let p = palette[ci];
                    let a = if alpha { alphas[idx] } else { p[3] };
                    let o = (y * width as usize + x) * 4;
                    out[o] = p[0];
                    out[o + 1] = p[1];
                    out[o + 2] = p[2];
                    out[o + 3] = a;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb565_expands_to_white_and_black() {
        assert_eq!(rgb565(0xFFFF), (255, 255, 255));
        assert_eq!(rgb565(0x0000), (0, 0, 0));
    }

    #[test]
    fn dxt1_solid_block_decodes_uniformly() {
        // one 4x4 block: c0 = white, c1 = black, all indices 0
        let mut block = Vec::new();
        block.extend_from_slice(&0xFFFFu16.to_le_bytes());
        block.extend_from_slice(&0x0000u16.to_le_bytes());
        block.extend_from_slice(&0u32.to_le_bytes());
        let img = dxt_decode(&block, 4, 4, false);
        assert_eq!(img.len(), 64);
        assert_eq!(&img[0..4], &[255, 255, 255, 255]);
    }

    #[test]
    fn rejects_non_vtf() {
        assert!(decode(&[0u8; 64]).is_err());
    }
}
