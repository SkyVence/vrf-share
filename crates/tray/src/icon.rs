//! The tray icon, drawn in code so the app ships no image files: a teal disc with a white "V".

pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let (cx, cy, r) = (s / 2.0, s / 2.0, s / 2.0 - 0.5);
    // The "V": two strokes from the top corners to the bottom centre.
    let a = (s * 0.27, s * 0.28);
    let b = (s * 0.50, s * 0.74);
    let c = (s * 0.73, s * 0.28);
    let half_width = s * 0.085;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let disc = (r - d + 0.5).clamp(0.0, 1.0);
            if disc == 0.0 {
                continue;
            }
            let v = seg_dist((fx, fy), a, b).min(seg_dist((fx, fy), b, c));
            let ink = (half_width - v + 0.5).clamp(0.0, 1.0);
            let teal = [0x14, 0x9e, 0x9a];
            let i = ((y * size + x) * 4) as usize;
            for k in 0..3 {
                px[i + k] = (teal[k] as f32 * (1.0 - ink) + 255.0 * ink) as u8;
            }
            px[i + 3] = (disc * 255.0) as u8;
        }
    }
    px
}

fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}
