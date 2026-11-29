//! Піктограма-мікрофон, намальована кодом (SDF + згладжування). Спільна для build.rs (app.ico)
//! і для трея (іконки станів), тож окремих файлів-картинок немає.

pub const ON: u8 = 0; // синя — готовий
pub const OFF: u8 = 1; // сіра, перекреслена — вимкнено
pub const REC: u8 = 2; // червона — запис
pub const BUSY: u8 = 3; // бурштинова — розпізнавання

fn color(state: u8) -> [u8; 3] {
    match state {
        OFF => [0x6B, 0x72, 0x80],
        REC => [0xE5, 0x48, 0x4D],
        BUSY => [0xF5, 0x9E, 0x0B],
        _ => [0x2D, 0x7F, 0xF9],
    }
}

fn seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let (dx, dy, ex, ey) = (px - ax, py - ay, bx - ax, by - ay);
    let t = ((dx * ex + dy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
    ((dx - ex * t).powi(2) + (dy - ey * t).powi(2)).sqrt() - r
}

/// Відстань до білого мікрофона (капсула + дуга-тримач + ніжка + основа).
fn mic(x: f32, y: f32) -> f32 {
    let capsule = seg(x, y, 0.5, 0.31, 0.5, 0.45, 0.125);
    let (cx, cy, r, w) = (0.5, 0.43, 0.225, 0.04);
    let arc = if y >= cy {
        (((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r).abs() - w
    } else {
        seg(x, y, cx - r, cy, cx - r, cy, w).min(seg(x, y, cx + r, cy, cx + r, cy, w))
    };
    let stem = seg(x, y, 0.5, 0.66, 0.5, 0.78, w);
    let base = seg(x, y, 0.37, 0.785, 0.63, 0.785, w);
    capsule.min(arc).min(stem).min(base)
}

/// RGBA (без премноження), рядки зверху вниз.
pub fn draw(n: u32, state: u8) -> Vec<u8> {
    let [br, bg, bb] = color(state);
    let nf = n as f32;
    let cov = |d: f32| (0.5 - d * nf).clamp(0.0, 1.0);
    let mut px = vec![0u8; (n * n * 4) as usize];
    for j in 0..n {
        for i in 0..n {
            let (x, y) = ((i as f32 + 0.5) / nf, (j as f32 + 0.5) / nf);
            let back = cov(((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt() - 0.48);
            let mut white = cov(mic(x, y));
            if state == OFF {
                let slash = seg(x, y, 0.24, 0.24, 0.76, 0.76, 0.045);
                white *= 1.0 - cov(slash - 0.05); // проміжок кольору фону навколо риски
                white = white.max(cov(slash));
            }
            let a = back.max(white);
            let k = (i + j * n) as usize * 4;
            if a > 0.0 {
                let w = white / a; // частка білого в цьому пікселі
                let mix = |c: u8| (c as f32 * (1.0 - w) + 255.0 * w).round() as u8;
                px[k..k + 4].copy_from_slice(&[mix(br), mix(bg), mix(bb), (a * 255.0).round() as u8]);
            }
        }
    }
    px
}

/// Файл .ico з кількома розмірами (32-біт BMP усередині).
#[allow(dead_code)]
pub fn ico(sizes: &[u32], state: u8) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&n| {
        let rgba = draw(n, state);
        let mask_row = n.div_ceil(32) as usize * 4;
        let mut b = Vec::new();
        for v in [40u32, n, n * 2] {
            b.extend(v.to_le_bytes());
        }
        b.extend(1u16.to_le_bytes());
        b.extend(32u16.to_le_bytes());
        for v in [0u32, n * n * 4 + mask_row as u32 * n, 0, 0, 0, 0] {
            b.extend(v.to_le_bytes());
        }
        for j in (0..n).rev() {
            for i in 0..n {
                let k = ((i + j * n) * 4) as usize;
                b.extend([rgba[k + 2], rgba[k + 1], rgba[k], rgba[k + 3]]);
            }
        }
        b.extend(std::iter::repeat_n(0u8, mask_row * n as usize));
        b
    }).collect();
    let mut out = Vec::new();
    out.extend([0u16, 1, sizes.len() as u16].iter().flat_map(|v| v.to_le_bytes()));
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&n, img) in sizes.iter().zip(&images) {
        let d = if n >= 256 { 0 } else { n as u8 };
        out.extend([d, d, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}
