//! The app icon: an AntiqueWhite picture frame around a dark landscape with a hill and a
//! sun. Drawn in code at any size, so the exe icon (built by build.rs), the tray icon and
//! window icons all come from one design.

const FRAME: [f64; 3] = [250.0, 235.0, 215.0];
const INSIDE: [f64; 3] = [32.0, 32.0, 32.0];
const HILL: [f64; 3] = [128.0, 150.0, 120.0];
const SUN: [f64; 3] = [235.0, 200.0, 120.0];

/// RGBA pixels of the icon at `size` x `size`.
pub fn rgba(size: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let n = f64::from(size);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0; 3];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    // Sample position in 0..1 across the icon.
                    let u = (f64::from(x) + (f64::from(sx) + 0.5) / f64::from(SAMPLES)) / n;
                    let v = (f64::from(y) + (f64::from(sy) + 0.5) / f64::from(SAMPLES)) / n;
                    let c = color_at(u, v);
                    for i in 0..3 {
                        sum[i] += c[i];
                    }
                }
            }
            let count = f64::from(SAMPLES * SAMPLES);
            out.extend(sum.iter().map(|s| (s / count).round() as u8));
            out.push(255);
        }
    }
    out
}

/// The design in unit coordinates, matching the original 32 px drawing.
fn color_at(u: f64, v: f64) -> [f64; 3] {
    let (side, top) = (3.0 / 32.0, 5.0 / 32.0);
    if u < side || u >= 1.0 - side || v < top || v >= 1.0 - top {
        return FRAME;
    }
    let (sun_u, sun_v, sun_r) = (21.5 / 32.0, 12.0 / 32.0, 3.0 / 32.0);
    if (u - sun_u).powi(2) + (v - sun_v).powi(2) <= sun_r * sun_r {
        return SUN;
    }
    let hill_top = 18.5 / 32.0 + ((u - 11.5 / 32.0) / (7.0 / 32.0)).powi(2) * (3.0 / 32.0);
    if v >= hill_top { HILL } else { INSIDE }
}
