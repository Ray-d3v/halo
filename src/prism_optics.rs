//! Real background refraction & chromatic dispersion glass renderer
//! ported directly from prism-lens's calibrated SDF optics.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::model::{SLOT_COUNT, Slot};

pub const WIN_W: usize = 584;
pub const WIN_H: usize = 336;

// Must match ui.rs layout: padding(20), satellite_panel(272x284), gap(24), radial_ring(248x248)
pub const PANEL_X: usize = 20;
pub const PANEL_Y: usize = 26;
pub const PANEL_W: usize = 272;
pub const PANEL_H: usize = 284;

pub const RING_X: usize = 316; // 20 + 272 + 24
pub const RING_Y: usize = 44;  // (336 - 248) / 2
pub const RING_W: usize = 248;
pub const RING_H: usize = 248;

const RING_CENTER: f32 = 124.0;
const RING_INNER: f32 = 42.0;
const RING_OUTER: f32 = 104.0;
const RING_OUTER_ACTIVE: f32 = 112.0;
const RING_GAP_RAD: f32 = 0.065;

#[inline]
fn gaussian(x: f32, center: f32, width: f32) -> f32 {
    let d = (x - center) / width;
    (-0.5 * d * d).exp()
}

#[inline]
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sample_rgba(bg: &[u8], w: usize, h: usize, x: f32, y: f32) -> [f32; 3] {
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let p00 = (y0 * w + x0) * 4;
    let p10 = (y0 * w + x1) * 4;
    let p01 = (y1 * w + x0) * 4;
    let p11 = (y1 * w + x1) * 4;

    let mut out = [0.0f32; 3];
    for c in 0..3 {
        let top = bg[p00 + c] as f32 * (1.0 - fx) + bg[p10 + c] as f32 * fx;
        let bot = bg[p01 + c] as f32 * (1.0 - fx) + bg[p11 + c] as f32 * fx;
        out[c] = top * (1.0 - fy) + bot * fy;
    }
    out
}

/// prism-lens RoundedRect SDF (negative inside)
#[inline]
fn sdf_rounded_rect(x: f32, y: f32, hx: f32, hy: f32, corner: f32) -> f32 {
    let r = corner.max(0.0).min(hx.min(hy));
    let qx = x.abs() - (hx - r);
    let qy = y.abs() - (hy - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Renders the satellite panel (272x284) as a real refractive prism-lens glass surface
/// sampling from the full window backdrop `bg` (584x336 RGBA).
pub fn render_panel_glass(bg: &[u8], bg_w: usize, bg_h: usize, dark: bool) -> Vec<u8> {
    let mut out = vec![0u8; PANEL_W * PANEL_H * 4];
    if bg.len() < bg_w * bg_h * 4 {
        return out;
    }

    let hx = PANEL_W as f32 * 0.5;
    let hy = PANEL_H as f32 * 0.5;
    let corner = 20.0_f32;
    let ior = 1.50_f32;
    let dispersion = 0.036_f32; // vivid prismatic R/G/B separation on rim
    let bevel = 72.0_f32;
    let rim = 0.86_f32;

    // Subtle veil so foreground text/icons remain crisp while bent background shows clearly
    let (veil_rgb, veil_a) = if dark {
        ([14.0_f32, 18.0, 28.0], 0.36_f32)
    } else {
        ([250.0_f32, 252.0, 255.0], 0.24_f32)
    };

    for y in 0..PANEL_H {
        for x in 0..PANEL_W {
            let lx = x as f32 + 0.5 - hx;
            let ly = y as f32 + 0.5 - hy;
            let d = sdf_rounded_rect(lx, ly, hx, hy, corner);
            let coverage = (0.5 - d).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }

            let sx = (PANEL_X + x) as f32 + 0.5;
            let sy = (PANEL_Y + y) as f32 + 0.5;
            let t = ((lx / hx).powi(2) + (ly / hy).powi(2)).sqrt().min(1.0);
            let exponent = (4.0 * hx.min(hy) / bevel).clamp(2.0, 48.0);
            let fold = 0.016 * t * t + 0.422 * t.powf(exponent);

            let mut rgb = [0.0f32; 3];
            // R (0), G (1), B (2) — blue bends more strongly than red
            for c in 0..3 {
                let shift = (c as f32 - 1.0) * dispersion * 0.5;
                let index = (ior + shift).max(1.0);
                let strength = ((index - 1.0) / 0.5).clamp(0.0, 2.0);
                let scale = 1.0 - strength * (0.28 + fold);
                let dx = (lx * (scale - 1.0)).clamp(-120.0, 120.0);
                let dy = (ly * (scale - 1.0)).clamp(-120.0, 120.0);
                rgb[c] = sample_rgba(bg, bg_w, bg_h, sx + dx, sy + dy)[c];
            }

            // prism-lens calibrated dual-Gaussian rim shadow + specular highlight
            let edge = (-d).max(0.0);
            let dir_light = (0.72 - 0.28 * (lx / hx + ly / hy) * 0.5).clamp(0.35, 1.12);
            let shade = (gaussian(edge, 1.3, 0.85) * 0.42 + gaussian(edge, 5.5, 0.95) * 0.16) * rim;
            let shine = (gaussian(edge, 3.4, 1.0) * 0.34 + gaussian(edge, 8.0, 1.15) * 0.09)
                * rim
                * dir_light;

            let idx = (y * PANEL_W + x) * 4;
            for c in 0..3 {
                let refracted = (rgb[c] * (1.0 - shade) + 255.0 * shine).clamp(0.0, 255.0);
                // Keep outer bevel ultra-clear so the folded/dispersed rim shines vividly
                let edge_clear = smoothstep(4.0, 22.0, edge);
                let va = veil_a * (0.35 + 0.65 * edge_clear);
                let mixed = refracted * (1.0 - va) + veil_rgb[c] * va;
                out[idx + c] = mixed.clamp(0.0, 255.0).round() as u8;
            }
            out[idx + 3] = (coverage * 255.0).round() as u8;
        }
    }
    out
}

/// Renders the 6-sector radial ring (248x248) as real refractive prism-lens glass sectors
/// sampling from the full window backdrop `bg` (584x336 RGBA).
pub fn render_ring_glass(
    bg: &[u8],
    bg_w: usize,
    bg_h: usize,
    active_slot: Slot,
    hover_slot: Option<Slot>,
    dark: bool,
) -> Vec<u8> {
    let mut out = vec![0u8; RING_W * RING_H * 4];
    if bg.len() < bg_w * bg_h * 4 {
        return out;
    }

    let step = TAU / SLOT_COUNT as f32;
    let half_step = step * 0.5;
    let half_gap = RING_GAP_RAD * 0.5;
    let mag = 1.55_f32;
    let dispersion = 3.2_f32; // crisp chromatic split along sector glass rims
    let rim = 0.84_f32;

    for y in 0..RING_H {
        for x in 0..RING_W {
            let dx = x as f32 + 0.5 - RING_CENTER;
            let dy = y as f32 + 0.5 - RING_CENTER;
            let dist = dx.hypot(dy);
            if dist < RING_INNER - 2.0 || dist > RING_OUTER_ACTIVE + 3.0 {
                continue;
            }

            // Identify sector and signed distance inside the annular sector
            let mut angle = dy.atan2(dx) + FRAC_PI_2 + half_step;
            while angle < 0.0 {
                angle += TAU;
            }
            let s_idx = ((angle / step).floor() as usize) % SLOT_COUNT;
            let slot = Slot::from_index(s_idx);
            let local_a = angle - s_idx as f32 * step - half_step; // [-half_step, +half_step]
            let is_active = slot == active_slot;
            let is_hover = hover_slot == Some(slot);

            let r_out = if is_active {
                RING_OUTER_ACTIVE
            } else if is_hover {
                RING_OUTER + 4.0
            } else {
                RING_OUTER
            };

            // Approximate signed distance (in px) to the sector's 4 boundaries (negative inside)
            let d_outer = dist - r_out;
            let d_inner = RING_INNER - dist;
            let d_ang = (local_a.abs() - (half_step - half_gap)) * dist;
            let d = d_outer.max(d_inner).max(d_ang);
            let coverage = (0.5 - d).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }

            // Local coordinates relative to this sector's optical center for convex lens refraction
            let mid_a = slot.center_angle();
            let mid_r = (RING_INNER + r_out) * 0.5;
            let scx = mid_a.cos() * mid_r;
            let scy = mid_a.sin() * mid_r;
            let lx = dx - scx;
            let ly = dy - scy;
            let sector_r = (r_out - RING_INNER) * 0.65;
            let t = (lx.hypot(ly) / sector_r).min(1.0);

            // prism-lens convex magnification + perimeter fold
            let edge_fold = smoothstep(0.70, 0.99, t);
            let scale = 1.0 / mag + (1.0 - 1.0 / mag) * 0.88 * t * t - 0.44 * edge_fold;
            let split = dispersion * t * t / sector_r;

            let bg_cx = RING_X as f32 + RING_CENTER + scx;
            let bg_cy = RING_Y as f32 + RING_CENTER + scy;

            // R (+split), G (0), B (-split) chromatic refraction
            let rgb = [
                sample_rgba(bg, bg_w, bg_h, bg_cx + lx * (scale + split), bg_cy + ly * (scale + split))[0],
                sample_rgba(bg, bg_w, bg_h, bg_cx + lx * scale, bg_cy + ly * scale)[1],
                sample_rgba(bg, bg_w, bg_h, bg_cx + lx * (scale - split), bg_cy + ly * (scale - split))[2],
            ];

            // Dual-Gaussian glass edge shadow & directional highlight (prism-lens signature)
            let edge = (-d).max(0.0);
            let dark_rim = if edge < 14.0 {
                (gaussian(edge, 1.4, 1.0) * 0.48 + gaussian(edge, 5.4, 1.0) * 0.22) * rim
            } else {
                0.0
            };
            let light_rim = if edge < 14.0 {
                (gaussian(edge, 3.2, 0.95) * 0.38 + gaussian(edge, 7.6, 1.4) * 0.11)
                    * (0.68 + 0.32 * (-dx - dy) / (RING_OUTER_ACTIVE * 1.414)).clamp(0.25, 1.0)
                    * rim
            } else {
                0.0
            };

            let (tint_rgb, tint_a) = if is_active {
                ([47.0_f32, 129.0, 247.0], 0.46_f32)
            } else if is_hover {
                if dark {
                    ([220.0, 234.0, 255.0], 0.18)
                } else {
                    ([255.0, 255.0, 255.0], 0.22)
                }
            } else if dark {
                ([18.0, 24.0, 38.0], 0.14)
            } else {
                ([255.0, 255.0, 255.0], 0.10)
            };

            let idx = (y * RING_W + x) * 4;
            for c in 0..3 {
                let refracted = (rgb[c] * (1.0 - dark_rim) + 255.0 * light_rim).clamp(0.0, 255.0);
                let mixed = refracted * (1.0 - tint_a) + tint_rgb[c] * tint_a;
                out[idx + c] = mixed.clamp(0.0, 255.0).round() as u8;
            }
            out[idx + 3] = (coverage * 255.0).round() as u8;
        }
    }
    out
}

/// Loads the bundled high-contrast typography demo backdrop (584x336 RGBA) for headless previews.
pub fn demo_backdrop_rgba() -> Vec<u8> {
    let raw = include_bytes!("../assets/demo-backdrop.raw");
    if raw.len() == WIN_W * WIN_H * 4 {
        raw.to_vec()
    } else {
        vec![230u8; WIN_W * WIN_H * 4]
    }
}
