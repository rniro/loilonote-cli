//! 最小の PNG 生成（提出用サムネイル）
//!
//! サムネイルは「白い 240x180 / 480x360 の画像」で足りる（旧 JS 版の
//! `--blank` と同じ）。外部クレートは deflate だけ使う。

use std::io::Write;

/// 単色 PNG（RGB 8bit）を作る
pub fn solid_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8bit, truecolor, deflate, filter0, no interlace
    chunk(&mut out, b"IHDR", &ihdr);

    // 各行 = フィルタ種別 0 + RGB * width
    let mut raw = Vec::with_capacity((1 + width as usize * 3) * height as usize);
    let mut row = Vec::with_capacity(1 + width as usize * 3);
    row.push(0u8);
    for _ in 0..width {
        row.extend_from_slice(&rgb);
    }
    for _ in 0..height {
        raw.extend_from_slice(&row);
    }

    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&raw).expect("deflate は失敗しない");
    let idat = enc.finish().expect("deflate は失敗しない");
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    c ^ 0xffff_ffff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_known_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn png_has_signature_and_size() {
        let p = solid_png(240, 180, [255, 255, 255]);
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // IHDR の幅・高さ（署名8 + 長さ4 + 型4 の後）
        assert_eq!(u32::from_be_bytes([p[16], p[17], p[18], p[19]]), 240);
        assert_eq!(u32::from_be_bytes([p[20], p[21], p[22], p[23]]), 180);
        assert!(p.ends_with(&[0xae, 0x42, 0x60, 0x82])); // IEND の CRC
    }
}
