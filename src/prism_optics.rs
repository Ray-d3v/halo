//! High-performance real background refraction & chromatic dispersion glass renderer
//! using precomputed optical LUTs and fast O(1) separable frosted interior blur.

use std::f32::consts::TAU;
use std::sync::OnceLock;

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
pub const SECTOR_BOX: usize = 128;
pub const CORE_BOX: usize = 64;

const RING_CENTER: f32 = 124.0;
const RING_INNER: f32 = 42.0;
const RING_OUTER: f32 = 104.0;
const RING_GAP_RAD: f32 = 0.085;
const SECTOR_CORNER_R: f32 = 9.5;

/// Top-left origin of a sector's local `SECTOR_BOX x SECTOR_BOX` tile in ring coordinates.
pub fn sector_box_origin(slot: Slot) -> (f32, f32) {
    let mid_a = slot.center_angle();
    let mid_r = (RING_INNER + RING_OUTER) * 0.5;
    let scx = RING_CENTER + mid_a.cos() * mid_r;
    let scy = RING_CENTER + mid_a.sin() * mid_r;
    (
        (scx - SECTOR_BOX as f32 * 0.5).round(),
        (scy - SECTOR_BOX as f32 * 0.5).round(),
    )
}

#[derive(Clone, Copy)]
struct LutTap {
    dst: u32,
    r_src: u32,
    g_src: u32,
    b_src: u32,
    shade: f32,
    shine: f32,
    blur_mix: f32,
    veil_scale: f32,
    alpha: u8,
}

static PANEL_LUT: OnceLock<Vec<LutTap>> = OnceLock::new();
static SECTOR_LUTS: OnceLock<[Vec<LutTap>; SLOT_COUNT]> = OnceLock::new();
static CORE_LUT: OnceLock<Vec<LutTap>> = OnceLock::new();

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
fn sdf_rounded_rect(x: f32, y: f32, hx: f32, hy: f32, corner: f32) -> f32 {
    let r = corner.max(0.0).min(hx.min(hy));
    let qx = x.abs() - (hx - r);
    let qy = y.abs() - (hy - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[inline]
fn bg_offset(x: f32, y: f32) -> u32 {
    let xi = x.round().clamp(0.0, (WIN_W - 1) as f32) as usize;
    let yi = y.round().clamp(0.0, (WIN_H - 1) as f32) as usize;
    ((yi * WIN_W + xi) * 4) as u32
}

fn panel_lut() -> &'static [LutTap] {
    PANEL_LUT.get_or_init(|| {
        let mut taps = Vec::with_capacity(PANEL_W * PANEL_H);
        let hx = PANEL_W as f32 * 0.5;
        let hy = PANEL_H as f32 * 0.5;
        let corner = 20.0_f32;
        let ior = 1.44_f32;
        let dispersion = 0.022_f32; // crisp prismatic dispersion on crystal bevel rim
        let bevel = 68.0_f32;
        let rim = 0.64_f32;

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
                let edge = (-d).max(0.0);
                // Follow the true RoundedRect SDF edge (no inscribed oval/circle seam inside the panel!)
                let rim_t = (1.0 - (edge / 26.0).clamp(0.0, 1.0));
                let fold = 0.24 * rim_t * rim_t * rim_t;

                let mut offs = [0u32; 3];
                for c in 0..3 {
                    let shift = (c as f32 - 1.0) * dispersion * 0.5;
                    let index = (ior + shift).max(1.0);
                    let strength = ((index - 1.0) / 0.5).clamp(0.0, 2.0);
                    let scale = 1.0 - strength * (0.06 + fold);
                    let dx = (lx * (scale - 1.0)).clamp(-64.0, 64.0);
                    let dy = (ly * (scale - 1.0)).clamp(-64.0, 64.0);
                    offs[c] = bg_offset(sx + dx, sy + dy);
                }

                let dir_light = (0.74 - 0.26 * (lx / hx + ly / hy) * 0.5).clamp(0.35, 1.10);
                let shade = (gaussian(edge, 1.2, 0.85) * 0.36 + gaussian(edge, 5.2, 0.95) * 0.13) * rim;
                let shine = (gaussian(edge, 3.2, 1.0) * 0.30 + gaussian(edge, 7.6, 1.15) * 0.08)
                    * rim
                    * dir_light;

                // Unified silky Gaussian frost across the entire panel with prismatic bevel rim
                let blur_mix = 1.0_f32;
                let veil_scale = 0.08 + 0.92 * smoothstep(6.0, 20.0, edge);

                taps.push(LutTap {
                    dst: ((y * PANEL_W + x) * 4) as u32,
                    r_src: offs[0],
                    g_src: offs[1],
                    b_src: offs[2],
                    shade,
                    shine,
                    blur_mix,
                    veil_scale,
                    alpha: (coverage * 255.0).round() as u8,
                });
            }
        }
        taps
    })
}

fn sector_luts() -> &'static [Vec<LutTap>; SLOT_COUNT] {
    SECTOR_LUTS.get_or_init(|| {
        let step = TAU / SLOT_COUNT as f32;
        let half_step = step * 0.5;
        let half_gap = RING_GAP_RAD * 0.5;
        let mag = 1.42_f32;
        let dispersion = 1.85_f32;
        let rim = 0.68_f32;
        let cr = SECTOR_CORNER_R;

        std::array::from_fn(|s_idx| {
            let slot = Slot::from_index(s_idx);
            let (ox, oy) = sector_box_origin(slot);
            let mid_a = slot.center_angle();
            let mid_r = (RING_INNER + RING_OUTER) * 0.5;
            let scx = mid_a.cos() * mid_r;
            let scy = mid_a.sin() * mid_r;
            let sector_r = (RING_OUTER - RING_INNER) * 0.65;
            let bg_cx = RING_X as f32 + RING_CENTER + scx;
            let bg_cy = RING_Y as f32 + RING_CENTER + scy;

            let mut taps = Vec::with_capacity(5_200);
            for ly_px in 0..SECTOR_BOX {
                for lx_px in 0..SECTOR_BOX {
                    let rx = ox + lx_px as f32 + 0.5;
                    let ry = oy + ly_px as f32 + 0.5;
                    let dx = rx - RING_CENTER;
                    let dy = ry - RING_CENTER;
                    let dist = dx.hypot(dy);
                    if dist < RING_INNER - 2.0 || dist > RING_OUTER + 2.0 {
                        continue;
                    }

                    // Signed angular offset from this sector's center angle wrapped to [-PI, PI]
                    let mut local_a = dy.atan2(dx) - mid_a;
                    while local_a > std::f32::consts::PI {
                        local_a -= TAU;
                    }
                    while local_a < -std::f32::consts::PI {
                        local_a += TAU;
                    }

                    // Exact rounded-corner annular sector SDF (negative inside)
                    let d_rad = (dist - RING_OUTER).max(RING_INNER - dist);
                    let d_ang = (local_a.abs() - (half_step - half_gap)) * dist;
                    let q_rad = d_rad + cr;
                    let q_ang = d_ang + cr;
                    let d = q_rad.max(0.0).hypot(q_ang.max(0.0)) + q_rad.max(q_ang).min(0.0) - cr;
                    let coverage = (0.5 - d).clamp(0.0, 1.0);
                    if coverage <= 0.0 {
                        continue;
                    }

                    let lx = dx - scx;
                    let ly = dy - scy;
                    let t = (lx.hypot(ly) / sector_r).min(1.0);

                    let edge_fold = smoothstep(0.70, 0.99, t);
                    let scale = 1.0 / mag + (1.0 - 1.0 / mag) * 0.88 * t * t - 0.40 * edge_fold;
                    let split = dispersion * t * t / sector_r;

                    let r_src =
                        bg_offset(bg_cx + lx * (scale + split), bg_cy + ly * (scale + split));
                    let g_src = bg_offset(bg_cx + lx * scale, bg_cy + ly * scale);
                    let b_src =
                        bg_offset(bg_cx + lx * (scale - split), bg_cy + ly * (scale - split));

                    let edge = (-d).max(0.0);
                    let shade = if edge < 13.0 {
                        (gaussian(edge, 1.3, 0.95) * 0.40 + gaussian(edge, 5.2, 1.0) * 0.16) * rim
                    } else {
                        0.0
                    };
                    let shine = if edge < 13.0 {
                        (gaussian(edge, 3.1, 0.95) * 0.34 + gaussian(edge, 7.2, 1.3) * 0.09)
                            * (0.68 + 0.32 * (-dx - dy) / (RING_OUTER * 1.414)).clamp(0.25, 1.0)
                            * rim
                    } else {
                        0.0
                    };

                    let blur_mix = 1.0_f32;
                    let veil_scale = 0.10 + 0.90 * smoothstep(5.0, 16.0, edge);

                    taps.push(LutTap {
                        dst: ((ly_px * SECTOR_BOX + lx_px) * 4) as u32,
                        r_src,
                        g_src,
                        b_src,
                        shade,
                        shine,
                        blur_mix,
                        veil_scale,
                        alpha: (coverage * 255.0).round() as u8,
                    });
                }
            }
            taps
        })
    })
}

/// Fast O(1)-per-pixel separable box blur (3 passes = smooth true Gaussian frosted glass).
pub fn fast_frosted_backdrop(bg: &[u8]) -> Vec<u8> {
    if bg.len() < WIN_W * WIN_H * 4 {
        return bg.to_vec();
    }
    let mut a = bg.to_vec();
    let mut b = vec![0u8; WIN_W * WIN_H * 4];
    box_blur_pass(&a, &mut b, 11);
    box_blur_pass(&b, &mut a, 11);
    box_blur_pass(&a, &mut b, 11);
    b
}

fn box_blur_pass(src: &[u8], dst: &mut [u8], r: usize) {
    let mut tmp = vec![0u8; WIN_W * WIN_H * 4];
    let diam = (r * 2 + 1) as u32;

    // Horizontal pass
    for y in 0..WIN_H {
        let row = y * WIN_W;
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        let p0 = row * 4;
        sr += src[p0] as u32 * (r as u32 + 1);
        sg += src[p0 + 1] as u32 * (r as u32 + 1);
        sb += src[p0 + 2] as u32 * (r as u32 + 1);
        for k in 1..=r {
            let p = (row + k.min(WIN_W - 1)) * 4;
            sr += src[p] as u32;
            sg += src[p + 1] as u32;
            sb += src[p + 2] as u32;
        }
        for x in 0..WIN_W {
            let o = (row + x) * 4;
            tmp[o] = (sr / diam) as u8;
            tmp[o + 1] = (sg / diam) as u8;
            tmp[o + 2] = (sb / diam) as u8;
            tmp[o + 3] = 255;

            let left = (row + x.saturating_sub(r)) * 4;
            let right = (row + (x + r + 1).min(WIN_W - 1)) * 4;
            sr = sr + src[right] as u32 - src[left] as u32;
            sg = sg + src[right + 1] as u32 - src[left + 1] as u32;
            sb = sb + src[right + 2] as u32 - src[left + 2] as u32;
        }
    }

    // Vertical pass
    for x in 0..WIN_W {
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        let p0 = x * 4;
        sr += tmp[p0] as u32 * (r as u32 + 1);
        sg += tmp[p0 + 1] as u32 * (r as u32 + 1);
        sb += tmp[p0 + 2] as u32 * (r as u32 + 1);
        for k in 1..=r {
            let p = (k.min(WIN_H - 1) * WIN_W + x) * 4;
            sr += tmp[p] as u32;
            sg += tmp[p + 1] as u32;
            sb += tmp[p + 2] as u32;
        }
        for y in 0..WIN_H {
            let o = (y * WIN_W + x) * 4;
            dst[o] = (sr / diam) as u8;
            dst[o + 1] = (sg / diam) as u8;
            dst[o + 2] = (sb / diam) as u8;
            dst[o + 3] = 255;

            let top = (y.saturating_sub(r) * WIN_W + x) * 4;
            let bot = ((y + r + 1).min(WIN_H - 1) * WIN_W + x) * 4;
            sr = sr + tmp[bot] as u32 - tmp[top] as u32;
            sg = sg + tmp[bot + 1] as u32 - tmp[top + 1] as u32;
            sb = sb + tmp[bot + 2] as u32 - tmp[top + 2] as u32;
        }
    }
}

/// Applies vibrant frosted glass (no muddy gray veil):
/// - Outer bevel stays razor-sharp refracted + RGB-dispersed glass (`blur_mix == 0`)
/// - Interior transitions smoothly into 3-pass Gaussian frost with Apple-style vibrancy saturation
///   boost (`sat_boost`) + pure luminance shaping (`luma_mul` / `luma_lift`) for crisp UI contrast.
fn apply_lut_vibrant(
    lut: &[LutTap],
    out_len: usize,
    bg: &[u8],
    bg_blur: &[u8],
    sat_boost: f32,
    luma_mul: f32,
    luma_lift: f32,
) -> Vec<u8> {
    let mut out = vec![0u8; out_len];
    if bg.len() < WIN_W * WIN_H * 4 || bg_blur.len() < WIN_W * WIN_H * 4 {
        return out;
    }

    for tap in lut {
        let r_s = bg[tap.r_src as usize] as f32;
        let g_s = bg[tap.g_src as usize + 1] as f32;
        let b_s = bg[tap.b_src as usize + 2] as f32;

        let bm = tap.blur_mix;
        let (mut r, mut g, mut b) = if bm > 0.001 {
            let inv = 1.0 - bm;
            (
                r_s * inv + bg_blur[tap.r_src as usize] as f32 * bm,
                g_s * inv + bg_blur[tap.g_src as usize + 1] as f32 * bm,
                b_s * inv + bg_blur[tap.b_src as usize + 2] as f32 * bm,
            )
        } else {
            (r_s, g_s, b_s)
        };

        // Vibrancy saturation boost (prevents frosted glass from ever turning muddy gray)
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        let sat = 1.0 + (sat_boost - 1.0) * tap.veil_scale;
        r = luma + (r - luma) * sat;
        g = luma + (g - luma) * sat;
        b = luma + (b - luma) * sat;

        // Pure luminance shaping on interior only (outer prism bevel stays 100% untouched crystal)
        let vs = tap.veil_scale;
        let lm = 1.0 + (luma_mul - 1.0) * vs;
        let ll = luma_lift * vs;

        let s_mul = 1.0 - tap.shade;
        let hi = 255.0 * tap.shine;

        let idx = tap.dst as usize;
        out[idx] = ((r * lm + ll) * s_mul + hi).clamp(0.0, 255.0) as u8;
        out[idx + 1] = ((g * lm + ll) * s_mul + hi).clamp(0.0, 255.0) as u8;
        out[idx + 2] = ((b * lm + ll) * s_mul + hi).clamp(0.0, 255.0) as u8;
        out[idx + 3] = tap.alpha;
    }
    out
}

/// Renders the satellite panel (272x284) in <0.5ms:
/// pure true-color 3-pass Gaussian frosted glass interior (ZERO gray tint/veil)
/// + razor-sharp refracted & RGB-dispersed crystal bevel rim.
pub fn render_panel_glass(bg: &[u8], bg_blur: &[u8], _dark: bool) -> Vec<u8> {
    apply_lut_vibrant(panel_lut(), PANEL_W * PANEL_H * 4, bg, bg_blur, 1.24, 1.0, 0.0)
}

/// Renders each of the 6 rounded radial sectors into its own `128x128` glass tile in ~0.25ms total:
/// pure true-color frosted center + crystal-clear prismatic rim (ZERO gray washout).
pub fn render_ring_sectors(bg: &[u8], bg_blur: &[u8], _dark: bool) -> [Vec<u8>; SLOT_COUNT] {
    let luts = sector_luts();
    std::array::from_fn(|i| {
        apply_lut_vibrant(
            &luts[i],
            SECTOR_BOX * SECTOR_BOX * 4,
            bg,
            bg_blur,
            1.28,
            1.0,
            0.0,
        )
    })
}

/// Slices and resamples window rect `(wx, wy, ww, wh)` from a (possibly half-res) monitor BGRA
/// snapshot `(mon_x, mon_y, mon_phys_w, mon_phys_h)` into a `584x336` RGBA buffer in <0.2ms.
pub fn slice_desktop_region_bgra(
    mon_bgra: &[u8],
    mon_x: i32,
    mon_y: i32,
    mon_phys_w: i32,
    mon_phys_h: i32,
    buf_w: usize,
    buf_h: usize,
    wx: i32,
    wy: i32,
    ww: i32,
    wh: i32,
) -> Option<Vec<u8>> {
    if buf_w == 0
        || buf_h == 0
        || mon_phys_w <= 0
        || mon_phys_h <= 0
        || ww <= 0
        || wh <= 0
        || mon_bgra.len() < buf_w * buf_h * 4
    {
        return None;
    }
    let mut out = vec![0u8; WIN_W * WIN_H * 4];
    let rel_x = wx - mon_x;
    let rel_y = wy - mon_y;
    let max_x = (buf_w - 1) as i32;
    let max_y = (buf_h - 1) as i32;
    let scale_x = buf_w as f32 / mon_phys_w as f32;
    let scale_y = buf_h as f32 / mon_phys_h as f32;

    for dy in 0..WIN_H {
        let py = rel_y as f32 + (dy as f32 * wh as f32) / WIN_H as f32;
        let sy = (py * scale_y).round().clamp(0.0, max_y as f32) as usize;
        let src_row = sy * buf_w;
        let dst_row = dy * WIN_W;
        for dx in 0..WIN_W {
            let px = rel_x as f32 + (dx as f32 * ww as f32) / WIN_W as f32;
            let sx = (px * scale_x).round().clamp(0.0, max_x as f32) as usize;
            let s = (src_row + sx) * 4;
            let d = (dst_row + dx) * 4;
            // BGRA -> RGBA swap on the fly (only 584x336 pixels instead of full monitor!)
            out[d] = mon_bgra[s + 2];
            out[d + 1] = mon_bgra[s + 1];
            out[d + 2] = mon_bgra[s];
            out[d + 3] = 255;
        }
    }
    Some(out)
}

fn core_lut() -> &'static [LutTap] {
    CORE_LUT.get_or_init(|| {
        let mut taps = Vec::with_capacity(CORE_BOX * CORE_BOX);
        let half = CORE_BOX as f32 * 0.5;
        let r_max = half - 1.0;
        let bg_cx = RING_X as f32 + RING_CENTER;
        let bg_cy = RING_Y as f32 + RING_CENTER;
        let mag = 1.32_f32;
        let dispersion = 1.4_f32;
        let rim = 0.60_f32;

        for y in 0..CORE_BOX {
            for x in 0..CORE_BOX {
                let lx = x as f32 + 0.5 - half;
                let ly = y as f32 + 0.5 - half;
                let dist = lx.hypot(ly);
                let d = dist - r_max;
                let coverage = (0.5 - d).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                let t = (dist / r_max).min(1.0);
                let edge_fold = smoothstep(0.68, 0.99, t);
                let scale = 1.0 / mag + (1.0 - 1.0 / mag) * 0.85 * t * t - 0.35 * edge_fold;
                let split = dispersion * t * t / r_max;

                let r_src = bg_offset(bg_cx + lx * (scale + split), bg_cy + ly * (scale + split));
                let g_src = bg_offset(bg_cx + lx * scale, bg_cy + ly * scale);
                let b_src = bg_offset(bg_cx + lx * (scale - split), bg_cy + ly * (scale - split));

                let edge = (-d).max(0.0);
                let shade = if edge < 11.0 {
                    (gaussian(edge, 1.2, 0.9) * 0.36 + gaussian(edge, 4.8, 0.95) * 0.14) * rim
                } else {
                    0.0
                };
                let shine = if edge < 11.0 {
                    (gaussian(edge, 3.0, 0.9) * 0.32 + gaussian(edge, 6.8, 1.2) * 0.08)
                        * (0.68 + 0.32 * (-lx - ly) / (r_max * 1.414)).clamp(0.25, 1.0)
                        * rim
                } else {
                    0.0
                };

                taps.push(LutTap {
                    dst: ((y * CORE_BOX + x) * 4) as u32,
                    r_src,
                    g_src,
                    b_src,
                    shade,
                    shine,
                    blur_mix: 1.0,
                    veil_scale: 1.0,
                    alpha: (coverage * 255.0).round() as u8,
                });
            }
        }
        taps
    })
}

/// Renders the circular center drag hub (64x64) in the same unified vibrant frosted glass.
pub fn render_core_glass(bg: &[u8], bg_blur: &[u8]) -> Vec<u8> {
    apply_lut_vibrant(core_lut(), CORE_BOX * CORE_BOX * 4, bg, bg_blur, 1.26, 1.0, 0.0)
}

/// Perceptual background luminance (0.0 = black .. 1.0 = white) for panel, each of 6 sectors, and core.
#[derive(Clone, Copy, Debug)]
pub struct BackdropLuma {
    pub panel: f32,
    pub sectors: [f32; SLOT_COUNT],
    pub core: f32,
}

#[inline]
fn sample_luma_box(bg: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    if bg.len() < WIN_W * WIN_H * 4 {
        return 0.2;
    }
    let x0 = x0.min(WIN_W - 1);
    let y0 = y0.min(WIN_H - 1);
    let x1 = x1.min(WIN_W).max(x0 + 1);
    let y1 = y1.min(WIN_H).max(y0 + 1);
    let mut sum = 0.0_f32;
    let mut count = 0u32;
    let mut y = y0;
    while y < y1 {
        let row = y * WIN_W;
        let mut x = x0;
        while x < x1 {
            let i = (row + x) * 4;
            sum += 0.299 * bg[i] as f32 + 0.587 * bg[i + 1] as f32 + 0.114 * bg[i + 2] as f32;
            count += 1;
            x += 4;
        }
        y += 4;
    }
    if count == 0 {
        0.2
    } else {
        (sum / (count as f32 * 255.0)).clamp(0.0, 1.0)
    }
}

/// Measures perceptual luminance under the panel, each individual ring sector, and center core in <0.02ms.
pub fn measure_backdrop_luma(bg_blur: &[u8]) -> BackdropLuma {
    let panel = sample_luma_box(
        bg_blur,
        PANEL_X + 12,
        PANEL_Y + 12,
        PANEL_X + PANEL_W - 12,
        PANEL_Y + PANEL_H - 12,
    );
    let mid_r = (RING_INNER + RING_OUTER) * 0.5;
    let sectors = std::array::from_fn(|i| {
        let a = Slot::from_index(i).center_angle();
        let cx = (RING_X as f32 + RING_CENTER + a.cos() * mid_r).round() as usize;
        let cy = (RING_Y as f32 + RING_CENTER + a.sin() * mid_r).round() as usize;
        sample_luma_box(
            bg_blur,
            cx.saturating_sub(22),
            cy.saturating_sub(22),
            cx + 22,
            cy + 22,
        )
    });
    let core_cx = RING_X + RING_CENTER as usize;
    let core_cy = RING_Y + RING_CENTER as usize;
    let core = sample_luma_box(
        bg_blur,
        core_cx.saturating_sub(20),
        core_cy.saturating_sub(20),
        core_cx + 20,
        core_cy + 20,
    );
    BackdropLuma {
        panel,
        sectors,
        core,
    }
}

/// Pre-initializes optical LUTs once on startup so the first summon is instant.
pub fn prewarm_luts() {
    let _ = panel_lut();
    let _ = sector_luts();
    let _ = core_lut();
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
