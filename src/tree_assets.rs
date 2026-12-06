use image::GenericImageView;
use std::path::Path;

pub struct TreeImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn premultiply_rgba(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as f32 / 255.0;
        px[0] = (px[0] as f32 * a).round().clamp(0.0, 255.0) as u8;
        px[1] = (px[1] as f32 * a).round().clamp(0.0, 255.0) as u8;
        px[2] = (px[2] as f32 * a).round().clamp(0.0, 255.0) as u8;
    }
}

pub fn load_custom_tree_image(path: &str) -> Option<TreeImageData> {
    if path.trim().is_empty() || !Path::new(path).exists() {
        return None;
    }
    let img = image::open(path).ok()?;
    let (w, h) = img.dimensions();
    let max_dim = 1024;
    let img = if w > max_dim || h > max_dim {
        img.resize(max_dim, max_dim, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let (rw, rh) = img.dimensions();
    let mut rgba = img.to_rgba8().into_raw();
    premultiply_rgba(&mut rgba);
    Some(TreeImageData {
        width: rw,
        height: rh,
        rgba,
    })
}

#[inline]
fn blend_over_premul(dst: &mut [f32; 4], src_r: f32, src_g: f32, src_b: f32, src_a: f32) {
    let sa = src_a.clamp(0.0, 1.0);
    if sa <= 0.0001 {
        return;
    }
    let inv = 1.0 - sa;
    dst[0] = src_r * sa + dst[0] * inv;
    dst[1] = src_g * sa + dst[1] * inv;
    dst[2] = src_b * sa + dst[2] * inv;
    dst[3] = sa + dst[3] * inv;
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let out = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    out + qx.max(qy).min(0.0) - r
}

/// Evaluates cozy layered pine tree color in 280x370 reference coordinate space.
fn sample_procedural_tree(x: f32, y: f32) -> [f32; 4] {
    let mut col = [0.0f32; 4];
    let cx = 140.0f32;

    // 1. Soft floor shadow under pot
    let sx = (x - cx) / 52.0;
    let sy = (y - 356.0) / 11.0;
    let sr = (sx * sx + sy * sy).sqrt();
    if sr < 1.0 {
        let a = (1.0 - sr).powf(1.5) * 0.42;
        blend_over_premul(&mut col, 0.0, 0.0, 0.0, a);
    }

    // 2. Wooden pot body (trapezoid y=322..354) & pot rim (y=319..327)
    if y >= 321.0 && y <= 355.0 {
        let t = ((y - 322.0) / 32.0).clamp(0.0, 1.0);
        let half_w = 30.0 - t * 8.0;
        let dx = (x - cx).abs() - half_w;
        let dy = (y - 338.0).abs() - 16.0;
        let d = dx.max(dy);
        let aa = 1.0 - smoothstep(-0.8, 0.8, d);
        if aa > 0.0 {
            let side = ((x - (cx - 30.0)) / 60.0).clamp(0.0, 1.0);
            let pr = (0.54 * (1.0 - side) + 0.31 * side) * 1.0;
            let pg = 0.27 * (1.0 - side) + 0.14 * side;
            let pb = 0.16 * (1.0 - side) + 0.08 * side;
            blend_over_premul(&mut col, pr, pg, pb, aa);
        }
    }
    let rim_d = sd_rounded_box(x, y, cx, 323.0, 35.0, 4.0, 2.5);
    let rim_aa = 1.0 - smoothstep(-0.7, 0.7, rim_d);
    if rim_aa > 0.0 {
        blend_over_premul(&mut col, 0.43, 0.21, 0.13, rim_aa);
    }

    // 3. Trunk hint
    let trunk_d = sd_rounded_box(x, y, cx, 312.0, 9.0, 14.0, 2.0);
    let trunk_aa = 1.0 - smoothstep(-0.7, 0.7, trunk_d);
    if trunk_aa > 0.0 {
        blend_over_premul(&mut col, 0.26, 0.14, 0.08, trunk_aa);
    }

    // 4. Five layered scalloped pine bough tiers with delicate frosted edge tips
    struct Tier {
        top_y: f32,
        bot_y: f32,
        half_w: f32,
        scallops: f32,
        c1: [f32; 3],
        c2: [f32; 3],
    }
    let tiers = [
        Tier {
            top_y: 196.0,
            bot_y: 308.0,
            half_w: 112.0,
            scallops: 6.0,
            c1: [0.11, 0.36, 0.23],
            c2: [0.05, 0.21, 0.13],
        },
        Tier {
            top_y: 150.0,
            bot_y: 254.0,
            half_w: 94.0,
            scallops: 5.0,
            c1: [0.13, 0.41, 0.26],
            c2: [0.06, 0.24, 0.15],
        },
        Tier {
            top_y: 108.0,
            bot_y: 204.0,
            half_w: 76.0,
            scallops: 4.0,
            c1: [0.15, 0.46, 0.29],
            c2: [0.08, 0.29, 0.18],
        },
        Tier {
            top_y: 70.0,
            bot_y: 156.0,
            half_w: 57.0,
            scallops: 4.0,
            c1: [0.17, 0.51, 0.33],
            c2: [0.09, 0.33, 0.21],
        },
        Tier {
            top_y: 36.0,
            bot_y: 112.0,
            half_w: 39.0,
            scallops: 3.0,
            c1: [0.20, 0.56, 0.37],
            c2: [0.11, 0.38, 0.24],
        },
    ];

    for t in &tiers {
        let span_y = (t.bot_y - t.top_y).max(1.0);
        let ny = ((y - t.top_y) / span_y).clamp(0.0, 1.0);
        // Slightly curved convex pine silhouette
        let cur_half_w = t.half_w * ny.powf(0.86);
        let nx = ((x - cx) / t.half_w.max(1.0)).clamp(-1.0, 1.0);
        let scallop_wave = ((nx * 0.5 + 0.5) * t.scallops * std::f32::consts::PI)
            .sin()
            .abs()
            * 6.5;
        let arch = (1.0 - nx * nx).max(0.0) * 5.0;
        let effective_bot = t.bot_y - 3.0 + scallop_wave + arch;

        let d_side = (x - cx).abs() - cur_half_w;
        let d_top = t.top_y - y;
        let d_bot = y - effective_bot;
        let d = d_side.max(d_top).max(d_bot);

        let aa = 1.0 - smoothstep(-0.9, 0.9, d);
        if aa > 0.0 {
            let needle = ((x * 0.85 + y * 0.4).sin() * 0.5 + 0.5) * 0.06;
            let r = t.c1[0] * (1.0 - ny) + t.c2[0] * ny + needle;
            let g = t.c1[1] * (1.0 - ny) + t.c2[1] * ny + needle;
            let b = t.c1[2] * (1.0 - ny) + t.c2[2] * ny + needle * 1.1;
            blend_over_premul(&mut col, r.min(1.0), g.min(1.0), b.min(1.0), aa);

            // Delicate frosted edge sheen
            if d_side > -2.6 && d_side < 1.2 && y > t.top_y + 2.0 {
                let frost_a = (1.0 - (d_side + 0.7).abs() / 1.8).clamp(0.0, 1.0) * 0.22 * aa;
                blend_over_premul(&mut col, 0.84, 0.94, 1.0, frost_a);
            }
        }
    }

    // 5. Warm star topper around (140, 32)
    let st_x = x - 140.0;
    let st_y = y - 32.0;
    let dist_star = (st_x * st_x + st_y * st_y).sqrt();
    if dist_star < 22.0 {
        let halo = (1.0 - dist_star / 22.0).powf(2.0) * 0.70;
        blend_over_premul(&mut col, 1.0, 0.90, 0.50, halo);
    }
    if dist_star < 16.0 {
        let ang = st_y.atan2(st_x) + std::f32::consts::FRAC_PI_2;
        let sector = (ang * 2.5).cos().abs();
        let star_r = 6.2 + 7.8 * sector.powf(2.6);
        let star_aa = 1.0 - smoothstep(-0.8, 0.8, dist_star - star_r);
        if star_aa > 0.0 {
            let gy = ((y - 18.0) / 28.0).clamp(0.0, 1.0);
            let sr = 0.99 * (1.0 - gy) + 0.96 * gy;
            let sg = 0.94 * (1.0 - gy) + 0.62 * gy;
            let sb = 0.54 * (1.0 - gy) + 0.04 * gy;
            blend_over_premul(&mut col, sr, sg, sb, star_aa);
        }
    }

    col
}

pub fn build_default_tree_image() -> TreeImageData {
    // Render 2x supersampled (560x740 -> 280x370) so curves & star edges are super crisp.
    let w = 280u32 * 2;
    let h = 370u32 * 2;
    let mut rgba = vec![0u8; (w * h * 4) as usize];

    for py in 0..h {
        let fy = (py as f32 + 0.5) * 0.5;
        for px in 0..w {
            let fx = (px as f32 + 0.5) * 0.5;
            let c = sample_procedural_tree(fx, fy);
            let idx = ((py * w + px) * 4) as usize;
            rgba[idx] = (c[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[idx + 1] = (c[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[idx + 2] = (c[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[idx + 3] = (c[3].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    TreeImageData { width: w, height: h, rgba }
}
