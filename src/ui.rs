use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::sync::Arc;

use rune::color::hex;
use rune::tok::motion;
use rune::{
    AppHandle, ClipboardContent, Color, Curve, Cursor, Cx, Easing, El, Icon, Path, PointerPress,
    PopupItem, PopupMenu, ScrollSpec, Shadow, Shape, Spring, SurfaceFit, SystemMaterial, TextStyle,
    Transition, Tx, canvas, col, el, icon, oklcha, row, text, text_input,
};

use crate::icons;
use crate::model::{
    ClipItem, ClipKind, SLOT_COUNT, Slot, State, TransformOp, UpdateNotice, apply_transform,
    hit_test_ring,
};
use crate::prism_optics;
use crate::prism_shader;
use crate::storage;
use crate::updater;
use crate::win_ops;

pub const RING_SIZE: f32 = 248.0;
const RING_CENTER: f32 = RING_SIZE * 0.5;
const RING_INNER: f32 = 42.0;
const RING_OUTER: f32 = 104.0;
const RING_OUTER_ACTIVE: f32 = 112.0;
const RING_GAP_RAD: f32 = 0.085; // ~4.9 deg spacing gap for rounded pebbles, zero borders
const SECTOR_CORNER_R: f32 = 9.5;

#[derive(Clone, Copy)]
struct Palette {
    glass_top: Color,
    glass_bottom: Color,
    specular: Color,
    plate_top: Color,
    plate_bottom: Color,
    plate_2: Color,
    hover: Color,
    accent: Color,
    accent_hi: Color,
    accent_soft: Color,
    sector: Color,
    sector_hover: Color,
    sector_rim: Color,
    core: Color,
    text: Color,
    text_2: Color,
    icon: Color,
    icon_on: Color,
    icon_accent_fg: Color,
    shadow_ambient: Color,
    shadow_contact: Color,
}

fn c(code: &str) -> Color {
    hex(code).unwrap_or(Color::BLACK)
}

fn press_in() -> Curve {
    Curve::tween(0.11, Easing::EASE_OUT)
}

fn press_out() -> Curve {
    Curve::tween(0.24, Easing::EASE_OUT)
}

fn slot_swap_transition() -> Transition {
    Transition::opacity()
        .combined(Transition::scale(0.94))
        .combined(Transition::blur(6.0))
}

impl Palette {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                // Pure crystal glass dark: zero gray backdrop, crisp high-contrast floating plates
                glass_top: Color::BLACK.alpha(0.28),
                glass_bottom: Color::BLACK.alpha(0.36),
                specular: Color::WHITE.alpha(0.22),
                plate_top: Color::BLACK.alpha(0.36),
                plate_bottom: Color::BLACK.alpha(0.28),
                plate_2: Color::BLACK.alpha(0.24),
                hover: Color::WHITE.alpha(0.20),
                accent: oklcha(0.60, 0.20, 255.0, 0.94),
                accent_hi: oklcha(0.68, 0.18, 252.0, 0.98),
                accent_soft: oklcha(0.60, 0.20, 255.0, 0.28),
                sector: Color::BLACK.alpha(0.26),
                sector_hover: Color::WHITE.alpha(0.22),
                sector_rim: Color::WHITE.alpha(0.22),
                core: Color::BLACK.alpha(0.24),
                text: Color::WHITE.alpha(0.98),
                text_2: Color::WHITE.alpha(0.82),
                icon: Color::WHITE.alpha(0.92),
                icon_on: Color::WHITE,
                icon_accent_fg: Color::WHITE,
                shadow_ambient: Color::BLACK.alpha(0.32),
                shadow_contact: Color::BLACK.alpha(0.18),
            }
        } else {
            Self {
                // Pure crystal glass light: zero gray backdrop, crisp airy white floating plates
                glass_top: Color::WHITE.alpha(0.34),
                glass_bottom: Color::WHITE.alpha(0.24),
                specular: Color::WHITE.alpha(0.68),
                plate_top: Color::WHITE.alpha(0.74),
                plate_bottom: Color::WHITE.alpha(0.64),
                plate_2: Color::WHITE.alpha(0.56),
                hover: Color::WHITE.alpha(0.88),
                accent: oklcha(0.55, 0.21, 258.0, 0.94),
                accent_hi: oklcha(0.63, 0.19, 254.0, 0.98),
                accent_soft: oklcha(0.55, 0.21, 258.0, 0.20),
                sector: Color::WHITE.alpha(0.32),
                sector_hover: Color::WHITE.alpha(0.58),
                sector_rim: Color::WHITE.alpha(0.54),
                core: Color::WHITE.alpha(0.34),
                text: oklcha(0.14, 0.014, 255.0, 0.98),
                text_2: oklcha(0.34, 0.014, 255.0, 0.92),
                icon: oklcha(0.18, 0.016, 255.0, 0.94),
                icon_on: oklcha(0.10, 0.014, 255.0, 1.0),
                icon_accent_fg: Color::WHITE,
                shadow_ambient: oklcha(0.22, 0.025, 255.0, 0.14),
                shadow_contact: oklcha(0.22, 0.025, 255.0, 0.08),
            }
        }
    }
}

fn slot_icon(slot: Slot) -> &'static Icon {
    match slot {
        Slot::History => &icons::HISTORY,
        Slot::Transform => &icons::TRANSFORM,
        Slot::Capture => &icons::CAPTURE,
        Slot::Ocr => &icons::OCR,
        Slot::Memo => &icons::MEMO,
        Slot::Pin => &icons::PIN,
    }
}

fn slot_a11y_label(slot: Slot) -> &'static str {
    match slot {
        Slot::History => "クリップボード",
        Slot::Transform => "テキスト整形",
        Slot::Capture => "スクショ",
        Slot::Ocr => "OCR",
        Slot::Memo => "メモ",
        Slot::Pin => "固定・色",
    }
}

/// Builds a smooth rounded-corner annular sector polygon (`cr` px corner fillets).
fn sector_path(cx: f32, cy: f32, r_in: f32, r_out: f32, a0: f32, a1: f32) -> Path {
    let cr = SECTOR_CORNER_R
        .min((r_out - r_in) * 0.42)
        .min((a1 - a0) * r_in * 0.42);
    let r_out_c = r_out - cr;
    let r_in_c = r_in + cr;
    let da_out = (cr / r_out_c).clamp(-0.9, 0.9).asin();
    let da_in = (cr / r_in_c).clamp(-0.9, 0.9).asin();

    let a0_out = a0 + da_out;
    let a1_out = a1 - da_out;
    let a0_in = a0 + da_in;
    let a1_in = a1 - da_in;

    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(64);
    let mut push_arc = |acx: f32, acy: f32, r: f32, start: f32, end: f32, steps: usize| {
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = start + (end - start) * t;
            pts.push([acx + a.cos() * r, acy + a.sin() * r]);
        }
    };

    // 1. Outer-start corner fillet (tangent from left radial wall `a0 - FRAC_PI_2` to outer arc `a0_out`)
    let c1x = cx + a0_out.cos() * r_out_c;
    let c1y = cy + a0_out.sin() * r_out_c;
    push_arc(c1x, c1y, cr, a0 - FRAC_PI_2, a0_out, 6);

    // 2. Main outer arc
    push_arc(cx, cy, r_out, a0_out, a1_out, 16);

    // 3. Outer-end corner fillet (from `a1_out` to right radial wall `a1 + FRAC_PI_2`)
    let c2x = cx + a1_out.cos() * r_out_c;
    let c2y = cy + a1_out.sin() * r_out_c;
    push_arc(c2x, c2y, cr, a1_out, a1 + FRAC_PI_2, 6);

    // 4. Inner-end corner fillet (from right radial wall `a1 + FRAC_PI_2` to inner arc `a1_in + PI`)
    let c3x = cx + a1_in.cos() * r_in_c;
    let c3y = cy + a1_in.sin() * r_in_c;
    push_arc(c3x, c3y, cr, a1 + FRAC_PI_2, a1_in + std::f32::consts::PI, 6);

    // 5. Main inner arc (reverse)
    push_arc(cx, cy, r_in, a1_in, a0_in, 12);

    // 6. Inner-start corner fillet (from `a0_in + PI` to left radial wall `a0 + 3*PI/2`)
    let c4x = cx + a0_in.cos() * r_in_c;
    let c4y = cy + a0_in.sin() * r_in_c;
    push_arc(
        c4x,
        c4y,
        cr,
        a0_in + std::f32::consts::PI,
        a0 + 3.0 * FRAC_PI_2,
        6,
    );

    let mut p = Path::new();
    for (i, pt) in pts.into_iter().enumerate() {
        p = if i == 0 { p.move_to(pt) } else { p.line_to(pt) };
    }
    p.close()
}

/// Renders a single rounded sector in its local `128x128` tile coordinates for GPU overlays/fallback.
fn build_single_sector_shape(
    slot: Slot,
    p: Palette,
    is_active: bool,
    is_hover: bool,
    has_backdrop: bool,
) -> Shape {
    let mut shape = Shape::new();
    let box_sz = prism_optics::SECTOR_BOX as f32;
    let (ox, oy) = prism_optics::sector_box_origin(slot);
    let cx = RING_CENTER - ox;
    let cy = RING_CENTER - oy;

    let step = TAU / SLOT_COUNT as f32;
    let mid = slot.center_angle();
    let a0 = mid - step * 0.5 + RING_GAP_RAD * 0.5;
    let a1 = mid + step * 0.5 - RING_GAP_RAD * 0.5;

    let path = sector_path(cx, cy, RING_INNER, RING_OUTER, a0, a1);

    if has_backdrop {
        if is_active {
            shape = shape.fill_path(&path, p.accent.alpha(0.84));
        } else if is_hover {
            shape = shape.fill_path(&path, p.hover);
        }
    } else {
        let shadow_path = sector_path(cx, cy + 4.0, RING_INNER, RING_OUTER, a0, a1);
        shape = shape.fill_path(&shadow_path, p.shadow_contact.alpha(0.42));
        let fill = if is_active {
            p.accent
        } else if is_hover {
            p.sector_hover
        } else {
            p.sector
        };
        shape = shape.fill_path(&path, fill);
    }

    shape.view_box(box_sz, box_sz)
}

/// Computes bounded magnetic pull `(dx, dy)` toward `cursor` so each sector leans
/// playfully toward the cursor without chasing it all the way (jelly feel via GPU spring).
fn magnetic_pull(
    center_x: f32,
    center_y: f32,
    cursor: Option<(f32, f32)>,
    max_pull: f32,
    falloff: f32,
) -> (f32, f32) {
    let Some((mx, my)) = cursor else {
        return (0.0, 0.0);
    };
    let vx = mx - center_x;
    let vy = my - center_y;
    let dist = vx.hypot(vy);
    let weight = (-dist / falloff).exp();
    let strength = max_pull * weight;
    let scale = strength / (dist + 18.0);
    (vx * scale, vy * scale)
}

fn radial_ring(s: &State, p: Palette, _dark: bool) -> El {
    let has_backdrop = s.backdrop_rgba.is_some();
    let box_sz = prism_optics::SECTOR_BOX as f32;
    let mid_r = (RING_INNER + RING_OUTER) * 0.5;

    let mut ring = el()
        .key("radial-ring")
        .size(RING_SIZE, RING_SIZE)
        .cursor(Cursor::Pointer)
        .transition(
            Transition::opacity()
                .combined(Transition::scale(0.95))
                .combined(Transition::blur(2.5)),
        )
        .transition_motion(
            Curve::tween(0.14, Easing::EASE_OUT),
            Curve::tween(0.11, Easing::EASE_OUT),
        )
        .on_pointer_move_local(move |s: &mut State, ev, _| {
            let dx = ev.x - RING_CENTER;
            let dy = ev.y - RING_CENTER;
            let next = hit_test_ring(dx, dy, RING_INNER, RING_OUTER_ACTIVE + 6.0);
            if s.hover_slot != next {
                s.hover_slot = next;
            }
            // Quantize to 1.5px steps so magnetic jelly pull glides smoothly without micro-jitter
            let qx = (ev.x / 1.5).round() * 1.5;
            let qy = (ev.y / 1.5).round() * 1.5;
            if s.ring_cursor != Some((qx, qy)) {
                s.ring_cursor = Some((qx, qy));
            }
        })
        .on_hover_change(move |s: &mut State, inside, _| {
            if !inside && s.hover_slot.is_some() {
                s.hover_slot = None;
            }
        })
        .on_press_tx(move |s: &mut State, tx| {
            if let Some(slot) = s.hover_slot {
                s.commit_memo_editor();
                s.active_slot = slot;
                if slot == Slot::History {
                    sync_clipboard_now(tx);
                }
            }
        });

    // 6 independent rounded glass pebbles with staggered clockwise reveal & magnetic jelly springs
    for slot in Slot::ALL {
        let idx = slot.index();
        if idx >= s.reveal_step as usize {
            continue;
        }
        let is_active = s.active_slot == slot;
        let is_hover = s.hover_slot == Some(slot);
        let mid = slot.center_angle();
        let (ox, oy) = prism_optics::sector_box_origin(slot);
        let scx = RING_CENTER + mid.cos() * mid_r;
        let scy = RING_CENTER + mid.sin() * mid_r;

        // Active sector gently blooms outward; hovered & nearby sectors lean toward cursor
        let pop = if is_active {
            6.5
        } else if is_hover {
            2.5
        } else {
            0.0
        };
        let pop_x = mid.cos() * pop;
        let pop_y = mid.sin() * pop;

        let (pull_x, pull_y) = magnetic_pull(scx, scy, s.ring_cursor, 8.5, 320.0);

        let sector_light = if has_backdrop {
            s.sector_light_bg[idx]
        } else {
            !_dark
        };
        let fg = if is_active {
            p.icon_accent_fg
        } else if sector_light {
            if is_hover {
                oklcha(0.08, 0.014, 255.0, 1.0)
            } else {
                oklcha(0.14, 0.014, 255.0, 0.96)
            }
        } else if is_hover {
            Color::WHITE
        } else {
            Color::WHITE.alpha(0.95)
        };

        // Subtle soft contrast halo only when a sector straddles a bright/dark seam
        let on_seam = has_backdrop && !is_active && (0.34..=0.66).contains(&s.sector_luma[idx]);
        let seam_halo = if sector_light {
            Color::WHITE.alpha(0.46)
        } else {
            Color::BLACK.alpha(0.38)
        };

        // Icon centered inside this sector's 128x128 local tile
        let icon_x = (scx - ox) - 15.0;
        let icon_y = (scy - oy) - 15.0;

        let mut tile = el()
            .key(format!("sector-tile-{idx}"))
            .absolute(ox + pop_x + pull_x, oy + pop_y + pull_y)
            .size(box_sz, box_sz)
            .transition(
                Transition::opacity()
                    .combined(Transition::scale(0.52))
                    .combined(Transition::blur(5.0)),
            )
            .transition_motion(
                Curve::tween(0.28, Easing::EASE_OUT),
                Curve::tween(0.10, Easing::EASE_OUT),
            )
            .motion(Spring::new(0.42, 0.34));

        if has_backdrop {
            tile = tile.child(
                el().absolute(0.0, 0.0)
                    .size(box_sz, box_sz)
                    .pixels_fit(&s.sector_lens_px[idx], SurfaceFit::Fill),
            );
            if is_active || is_hover {
                tile = tile.child(
                    canvas(build_single_sector_shape(slot, p, is_active, is_hover, true))
                        .absolute(0.0, 0.0)
                        .size(box_sz, box_sz),
                );
            }
        } else {
            tile = tile.child(
                canvas(build_single_sector_shape(slot, p, is_active, is_hover, false))
                    .absolute(0.0, 0.0)
                    .size(box_sz, box_sz),
            );
        }

        let mut icon_slot = row()
            .key(format!("slot-{idx}"))
            .role("button")
            .label(slot_a11y_label(slot))
            .absolute(icon_x, icon_y)
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .cursor(Cursor::Pointer)
            .press_scale(0.86)
            .press_motion(press_in(), press_out())
            .on_press_tx(move |s: &mut State, tx| {
                s.commit_memo_editor();
                s.active_slot = slot;
                if slot == Slot::History {
                    sync_clipboard_now(tx);
                }
            });
        if on_seam {
            icon_slot = icon_slot.fill(seam_halo);
        }
        tile = tile.child(icon_slot.child(icon(slot_icon(slot), 19.0).color(fg)));

        ring = ring.child(tile);
    }

    // Center drag core: same unified vibrant Gaussian frosted glass with magnetic jelly lean
    let core_d = prism_optics::CORE_BOX as f32;
    let core_base = RING_CENTER - core_d * 0.5;
    let (core_px, core_py) = magnetic_pull(RING_CENTER, RING_CENTER, s.ring_cursor, 6.5, 320.0);
    let mut core_el = row()
        .key("ring-core")
        .absolute(core_base + core_px, core_base + core_py)
        .size(core_d, core_d)
        .center()
        .radius(core_d * 0.5)
        .motion(Spring::new(0.46, 0.32))
        .window_drag();
    if has_backdrop {
        core_el = core_el.child(
            el().absolute(0.0, 0.0)
                .size(core_d, core_d)
                .pixels_fit(&s.core_lens_px, SurfaceFit::Fill),
        );
    } else {
        core_el = core_el.fill(p.core);
    }
    let core_dot = if s.pinned_window {
        p.accent
    } else if has_backdrop && s.core_light_bg {
        oklcha(0.16, 0.014, 255.0, 0.72)
    } else if has_backdrop {
        Color::WHITE.alpha(0.80)
    } else {
        p.icon.alpha(0.65)
    };
    ring = ring.child(
        core_el.child(
            el().size(6.0, 6.0)
                .radius(3.0)
                .fill(core_dot),
        ),
    );

    ring
}

pub fn sync_clipboard_now(tx: &mut Tx) {
    tx.read_clipboard(|s: &mut State, content, _| {
        let t = content.text();
        if !t.trim().is_empty() {
            s.add_clip_text(t.to_owned());
        }
    });
}

pub fn preload_thumbnails(handle: AppHandle<State>) {
    let h_read = handle.clone();
    let paths: Arc<std::sync::Mutex<Vec<PathBuf>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
    let paths_w = paths.clone();
    h_read.update(move |s, _| {
        let mut list = Vec::new();
        for cap in s.captures.iter().take(6) {
            list.push(PathBuf::from(&cap.path));
        }
        for clip in s.clipboard.iter().take(12) {
            if clip.kind == ClipKind::Image {
                let p = PathBuf::from(&clip.content);
                if !list.contains(&p) {
                    list.push(p);
                }
            }
        }
        if let Ok(mut g) = paths_w.lock() {
            *g = list;
        }
    });
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        let list = paths
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        for p in list {
            if let Some(rgba) = win_ops::decode_thumbnail_rgba(&p, 244, 82) {
                let p2 = p.clone();
                handle.update(move |s, _| {
                    s.set_thumb_rgba(&p2, 244, 82, rgba);
                });
            }
        }
    });
}

pub fn sync_clipboard_image_async(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        let out = storage::captures_dir().join(format!("clip-{}.png", storage::now_unix()));
        if let Some(saved) = win_ops::save_clipboard_image(&out) {
            let thumb = win_ops::decode_thumbnail_rgba(&saved, 244, 82);
            handle.update(move |s, _| {
                if let Some(rgba) = thumb {
                    s.set_thumb_rgba(&saved, 244, 82, rgba);
                }
                let p_str = saved.to_string_lossy().into_owned();
                if !s.clipboard.iter().any(|c| c.kind == ClipKind::Image && c.content == p_str) {
                    s.add_capture(saved);
                }
            });
        }
    });
}

fn spawn_capture(handle: AppHandle<State>, fullscreen: bool) {
    handle.update(|s, _| {
        s.capture_busy = true;
        s.hover_hint = None;
    });
    handle.hide();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(45));
        let filename = format!("halo-{}.png", storage::now_unix());
        let out = storage::captures_dir().join(filename);
        let result = if fullscreen {
            win_ops::capture_fullscreen(&out)
        } else {
            win_ops::capture_region(&out)
        };
        let thumb = result
            .as_ref()
            .and_then(|p| win_ops::decode_thumbnail_rgba(p, 244, 82));
        handle.update(move |s, _| {
            s.capture_busy = false;
            if let Some(path) = result {
                if let Some(rgba) = thumb {
                    s.set_thumb_rgba(&path, 244, 82, rgba);
                }
                s.add_capture(path);
            }
        });
        handle.open();
        handle.focus();
    });
}

fn spawn_ocr(handle: AppHandle<State>, snip_first: bool) {
    handle.update(|s, _| {
        s.ocr_busy = true;
        s.hover_hint = None;
    });
    if snip_first {
        handle.hide();
    }
    std::thread::spawn(move || {
        if snip_first {
            std::thread::sleep(std::time::Duration::from_millis(140));
            let out = storage::captures_dir().join(format!("halo-ocr-{}.png", storage::now_unix()));
            let _ = win_ops::capture_region(&out);
        }
        let text = win_ops::ocr_clipboard_image();
        handle.update(move |s, tx| {
            s.ocr_busy = false;
            if let Some(extracted) = text {
                s.ocr_result = extracted.clone();
                s.add_clip_text(extracted.clone());
                tx.copy_rich(ClipboardContent::new(extracted));
            }
        });
        if snip_first {
            handle.open();
            handle.focus();
        }
    });
}

fn spawn_paste_text(handle: AppHandle<State>, content: String) {
    handle.update(|s, _| {
        s.hover_slot = None;
        s.hover_hint = None;
    });
    handle.hide();
    std::thread::spawn(move || {
        win_ops::paste_text_into_active_window(&content);
    });
}

fn spawn_paste_image(handle: AppHandle<State>, path: PathBuf) {
    handle.update(|s, _| {
        s.hover_slot = None;
        s.hover_hint = None;
    });
    handle.hide();
    std::thread::spawn(move || {
        win_ops::paste_image_into_active_window(&path);
    });
}

fn spawn_toggle_topmost(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        if let Some(is_top) = win_ops::toggle_previous_window_topmost() {
            handle.update(move |s, _| s.pinned_window = is_top);
        }
    });
}

fn spawn_eyedropper(handle: AppHandle<State>) {
    handle.update(|s, _| {
        s.hover_slot = None;
        s.hover_hint = None;
    });
    handle.hide();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(40));
        let picked = win_ops::pick_cursor_color();
        if let Some(hex_col) = picked {
            handle.update(move |s, tx| {
                s.add_color(hex_col.clone());
                tx.copy_rich(ClipboardContent::new(hex_col));
            });
        }
        handle.open();
        handle.focus();
    });
}

pub fn spawn_apply_update(handle: AppHandle<State>, version: String, download_url: String) {
    let ver_init = version.clone();
    handle.update(move |s, _| {
        s.updating = true;
        s.update_notice = UpdateNotice::Downloading {
            version: ver_init,
            percent: 0,
        };
    });
    std::thread::spawn(move || {
        let h_prog = handle.clone();
        let ver_prog = version.clone();
        let res = updater::download_and_spawn_swap(&download_url, move |pct| {
            let v = ver_prog.clone();
            h_prog.update(move |s, _| {
                s.update_notice = UpdateNotice::Downloading {
                    version: v,
                    percent: pct,
                };
            });
        });
        match res {
            Ok(()) => {
                let v = version.clone();
                handle.update(move |s, _| {
                    s.update_notice = UpdateNotice::Restarting { version: v };
                    s.commit_memo_editor();
                });
                std::thread::sleep(std::time::Duration::from_millis(650));
                handle.quit();
            }
            Err(_) => {
                handle.update(|s, _| {
                    s.updating = false;
                    s.update_notice = UpdateNotice::Failed;
                });
                std::thread::sleep(std::time::Duration::from_secs(3));
                handle.update(|s, _| {
                    if s.update_notice == UpdateNotice::Failed {
                        s.update_notice = UpdateNotice::Idle;
                    }
                });
            }
        }
    });
}

fn icon_btn(
    key: impl Into<String>,
    ic: &'static Icon,
    size: f32,
    label: &'static str,
    fg: Color,
    p: Palette,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label)
        .size(26.0, 26.0)
        .center()
        .radius(7.0)
        .continuous_corners()
        .fill(Color::TRANSPARENT)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .motion(motion::SNAPPY)
        .press_scale(0.90)
        .press_motion(press_in(), press_out())
        .on_hover_change(move |s: &mut State, inside, _| {
            if inside {
                s.hover_hint = Some(label);
            } else if s.hover_hint == Some(label) {
                s.hover_hint = None;
            }
        })
        .child(icon(ic, size).color(fg))
        .on_press_tx(on_press)
}

fn action_tile(
    key: &'static str,
    ic: &'static Icon,
    label: &'static str,
    active: bool,
    p: Palette,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let mut tile = row()
        .key(key)
        .role("button")
        .label(label)
        .grow(1.0)
        .h(46.0)
        .center()
        .radius(12.0)
        .continuous_corners()
        .gradient(
            if active { p.accent_hi } else { p.plate_top },
            if active { p.accent } else { p.plate_bottom },
        )
        .hover(if active { p.accent_hi } else { p.hover })
        .cursor(Cursor::Pointer)
        .motion(motion::SNAPPY)
        .press_scale(0.94)
        .press_motion(press_in(), press_out())
        .on_hover_change(move |s: &mut State, inside, _| {
            if inside {
                s.hover_hint = Some(label);
            } else if s.hover_hint == Some(label) {
                s.hover_hint = None;
            }
        })
        .child(icon(ic, 19.0).color(if active { p.icon_accent_fg } else { p.icon_on }))
        .on_press_tx(on_press);
    if active {
        tile = tile.box_shadow(Shadow::core_animation(0.0, 6.0, 16.0, p.accent.alpha(0.36)));
    }
    tile
}

fn empty_icon_well(ic: &'static Icon, p: Palette) -> El {
    row()
        .key("empty-well")
        .w_full()
        .grow(1.0)
        .center()
        .radius(11.0)
        .continuous_corners()
        .fill(p.plate_2)
        .child(icon(ic, 24.0).color(p.icon.alpha(0.65)))
}

fn open_clip_menu(item: &ClipItem, press: PointerPress, tx: &mut Tx) {
    let id = item.id;
    let content = item.content.clone();
    let menu = PopupMenu::new()
        .item(PopupItem::new("copy", "Copy"))
        .item(PopupItem::new("pin", if item.pinned { "Unpin" } else { "Pin" }))
        .separator()
        .item(PopupItem::new("remove", "Remove"));

    tx.popup_menu(menu, press, move |s: &mut State, picked, tx| match picked {
        Some("copy") => {
            s.copied_id = Some(id);
            tx.copy_rich(ClipboardContent::new(content.clone()));
        }
        Some("pin") => s.toggle_clip_pin(id),
        Some("remove") => s.remove_clip(id),
        _ => {}
    });
}

fn history_body(s: &State, p: Palette, handle: Option<Arc<AppHandle<State>>>) -> El {
    if s.clipboard.is_empty() {
        return empty_icon_well(&icons::HISTORY, p);
    }

    let mut list = col()
        .key("history-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(5.0)
        .scroll(ScrollSpec::default());

    for item in &s.clipboard {
        let id = item.id;
        let content_paste = item.content.clone();
        let item_menu = item.clone();
        let copied = s.copied_id == Some(id);
        let h_paste = handle.clone();

        if item.kind == ClipKind::Image {
            let path = PathBuf::from(&item.content);
            let visual = if let Some(px) = s.cached_thumb(&path) {
                el().w_full()
                    .h(72.0)
                    .radius(9.0)
                    .continuous_corners()
                    .clip_rounded(9.0)
                    .pixels_fit(px, SurfaceFit::Fill)
            } else if let Some(img) = s.thumbnail_for(&path) {
                el().w_full()
                    .h(72.0)
                    .radius(9.0)
                    .continuous_corners()
                    .clip_rounded(9.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
            } else {
                row()
                    .w_full()
                    .h(52.0)
                    .center()
                    .radius(9.0)
                    .continuous_corners()
                    .gradient(p.plate_top, p.plate_bottom)
                    .child(icon(&icons::IMAGE, 18.0).color(p.icon))
            };
            list = list.child(
                el().key(format!("clip-{id}"))
                    .w_full()
                    .cursor(Cursor::Pointer)
                    .on_hover_change(|s: &mut State, inside, _| {
                        if inside {
                            s.hover_hint = Some("クリックで画像を貼り付け");
                        } else if s.hover_hint == Some("クリックで画像を貼り付け") {
                            s.hover_hint = None;
                        }
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.copied_id = Some(id);
                        if let Some(h) = &h_paste {
                            spawn_paste_image((**h).clone(), path.clone());
                        } else {
                            let _ = tx.open_path(&path);
                        }
                    })
                    .on_secondary_press(move |_: &mut State, press, tx| {
                        open_clip_menu(&item_menu, press, tx);
                    })
                    .child(visual),
            );
            continue;
        }

        let leading = match item.kind {
            ClipKind::Color => el()
                .size(12.0, 12.0)
                .radius(6.0)
                .fill(c(item.content.trim())),
            ClipKind::Link => icon(&icons::LINK, 14.0).color(p.accent),
            _ => icon(&icons::TEXT, 14.0).color(p.icon),
        };

        let mut card = row()
            .key(format!("clip-{id}"))
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(10.0)
            .continuous_corners()
            .gradient(
                if copied { p.accent_soft } else { p.plate_top },
                if copied { p.accent_soft } else { p.plate_bottom },
            )
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .motion(motion::SNAPPY)
            .press_scale(0.97)
            .press_motion(press_in(), press_out())
            .on_hover_change(|s: &mut State, inside, _| {
                if inside {
                    s.hover_hint = Some("クリックで貼り付け");
                } else if s.hover_hint == Some("クリックで貼り付け") {
                    s.hover_hint = None;
                }
            })
            .on_press_tx(move |s: &mut State, tx| {
                s.copied_id = Some(id);
                if let Some(h) = &h_paste {
                    spawn_paste_text((**h).clone(), content_paste.clone());
                } else {
                    tx.copy_rich(ClipboardContent::new(content_paste.clone()));
                }
            })
            .on_secondary_press(move |_: &mut State, press, tx| {
                open_clip_menu(&item_menu, press, tx);
            })
            .child(leading)
            .child(
                text(item.single_line())
                    .font(TextStyle::new(12.0, 460.0))
                    .color(p.text)
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );

        if copied {
            card = card.child(icon(&icons::CHECK, 13.0).color(p.accent));
        } else if item.pinned {
            card = card.child(el().size(5.0, 5.0).radius(2.5).fill(p.accent));
        }
        list = list.child(card);
    }

    list
}

fn transform_body(s: &State, p: Palette, handle: Option<Arc<AppHandle<State>>>) -> El {
    let preview_str = s.latest_text_clip().unwrap_or("").to_owned();
    let preview = if preview_str.is_empty() {
        row()
            .w_full()
            .h(56.0)
            .center()
            .radius(10.0)
            .continuous_corners()
            .fill(p.plate_2)
            .child(icon(&icons::TEXT, 18.0).color(p.icon.alpha(0.6)))
    } else {
        row()
            .w_full()
            .h(56.0)
            .px(12.0)
            .py(10.0)
            .radius(10.0)
            .continuous_corners()
            .fill(p.plate_2)
            .child(
                text(preview_str)
                    .font(TextStyle::new(11.5, 450.0))
                    .color(p.text_2)
                    .truncate()
                    .w_full(),
            )
    };

    let run_op = |op: TransformOp| {
        let h_op = handle.clone();
        move |s: &mut State, tx: &mut Tx| {
            if let Some(src) = s.latest_text_clip().map(str::to_owned) {
                let out = apply_transform(&src, op);
                s.last_transform = Some(op);
                s.add_clip_text(out.clone());
                if let Some(h) = &h_op {
                    spawn_paste_text((**h).clone(), out);
                } else {
                    tx.copy_rich(ClipboardContent::new(out));
                }
            }
        }
    };

    let row1 = row()
        .w_full()
        .gap(8.0)
        .child(action_tile(
            "tx-plain",
            &icons::TEXT,
            "書式なし貼付",
            s.last_transform == Some(TransformOp::Plain),
            p,
            run_op(TransformOp::Plain),
        ))
        .child(action_tile(
            "tx-join",
            &icons::JOIN_LINES,
            "改行を連結",
            s.last_transform == Some(TransformOp::JoinLines),
            p,
            run_op(TransformOp::JoinLines),
        ))
        .child(action_tile(
            "tx-json",
            &icons::BRACES,
            "JSON整形",
            s.last_transform == Some(TransformOp::JsonPretty),
            p,
            run_op(TransformOp::JsonPretty),
        ));

    let row2 = row()
        .w_full()
        .gap(8.0)
        .child(action_tile(
            "tx-url",
            &icons::PERCENT,
            "URLデコード",
            s.last_transform == Some(TransformOp::UrlDecode),
            p,
            run_op(TransformOp::UrlDecode),
        ))
        .child(action_tile(
            "tx-dedup",
            &icons::DEDUP,
            "重複行を削除",
            s.last_transform == Some(TransformOp::DedupLines),
            p,
            run_op(TransformOp::DedupLines),
        ))
        .child(action_tile(
            "tx-compact",
            &icons::TRANSFORM,
            "空白を整理",
            s.last_transform == Some(TransformOp::CompactSpace),
            p,
            run_op(TransformOp::CompactSpace),
        ));

    col()
        .key("transform-body")
        .w_full()
        .grow(1.0)
        .gap(10.0)
        .child(preview)
        .child(row1)
        .child(row2)
}

fn capture_body(s: &State, p: Palette, handle: Arc<AppHandle<State>>) -> El {
    let h_region = handle.clone();
    let h_full = handle;

    let actions = row()
        .w_full()
        .gap(8.0)
        .child(action_tile(
            "cap-region",
            &icons::CAPTURE,
            "範囲スクショ",
            s.capture_busy,
            p,
            move |_, _| spawn_capture((*h_region).clone(), false),
        ))
        .child(action_tile(
            "cap-full",
            &icons::FULLSCREEN,
            "モニター全体",
            false,
            p,
            move |_, _| spawn_capture((*h_full).clone(), true),
        ))
        .child(action_tile(
            "cap-folder",
            &icons::FOLDER,
            "保存フォルダ",
            false,
            p,
            |_, tx| {
                let _ = tx.open_path(&storage::captures_dir());
            },
        ));

    let gallery = if s.captures.is_empty() {
        empty_icon_well(&icons::IMAGE, p)
    } else {
        let mut list = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(6.0)
            .scroll(ScrollSpec::default());
        for cap in s.captures.iter().take(6) {
            let path = PathBuf::from(&cap.path);
            let visual = if let Some(px) = s.cached_thumb(&path) {
                el().w_full()
                    .h(82.0)
                    .radius(9.0)
                    .continuous_corners()
                    .clip_rounded(9.0)
                    .pixels_fit(px, SurfaceFit::Fill)
            } else if let Some(img) = s.thumbnail_for(&path) {
                el().w_full()
                    .h(82.0)
                    .radius(9.0)
                    .continuous_corners()
                    .clip_rounded(9.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
            } else {
                row()
                    .w_full()
                    .h(44.0)
                    .center()
                    .radius(9.0)
                    .continuous_corners()
                    .gradient(p.plate_top, p.plate_bottom)
                    .child(icon(&icons::IMAGE, 18.0).color(p.icon))
            };
            list = list.child(
                el().key(format!("cap-{}", cap.id))
                    .w_full()
                    .cursor(Cursor::Pointer)
                    .on_press_tx(move |_: &mut State, tx| {
                        let _ = tx.open_path(&path);
                    })
                    .child(visual),
            );
        }
        list
    };

    col()
        .key("capture-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(actions)
        .child(gallery)
}

fn ocr_body(s: &State, p: Palette, handle: Arc<AppHandle<State>>) -> El {
    let h_clip = handle.clone();
    let h_snip = handle.clone();

    let actions = row()
        .w_full()
        .gap(8.0)
        .child(action_tile(
            "ocr-snip",
            &icons::CAPTURE,
            "範囲をOCR",
            s.ocr_busy,
            p,
            move |_, _| spawn_ocr((*h_snip).clone(), true),
        ))
        .child(action_tile(
            "ocr-clip",
            &icons::OCR,
            "クリップ画像をOCR",
            false,
            p,
            move |_, _| spawn_ocr((*h_clip).clone(), false),
        ));

    let result_box = if s.ocr_result.is_empty() {
        empty_icon_well(&icons::OCR, p)
    } else {
        let out = s.ocr_result.clone();
        let h_paste = handle;
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(12.0)
            .radius(12.0)
            .continuous_corners()
            .gradient(p.plate_top, p.plate_bottom)
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .press_scale(0.98)
            .press_motion(press_in(), press_out())
            .scroll(ScrollSpec::default())
            .on_hover_change(|s: &mut State, inside, _| {
                if inside {
                    s.hover_hint = Some("クリックで貼り付け");
                } else if s.hover_hint == Some("クリックで貼り付け") {
                    s.hover_hint = None;
                }
            })
            .on_press_tx(move |_: &mut State, _| {
                spawn_paste_text((*h_paste).clone(), out.clone());
            })
            .child(
                text(s.ocr_result.clone())
                    .font(TextStyle::new(12.0, 450.0))
                    .color(p.text)
                    .w_full()
                    .wrap(),
            )
    };

    col()
        .key("ocr-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(actions)
        .child(result_box)
}

fn memo_body(s: &State, p: Palette) -> El {
    let mut dots = row().gap(6.0).center_y();
    for i in 0..s.memos.len() {
        let active = i == s.active_memo;
        dots = dots.child(
            el().key(format!("memo-dot-{i}"))
                .role("button")
                .label("Memo page")
                .size(if active { 14.0 } else { 6.0 }, 6.0)
                .radius(3.0)
                .fill(if active { p.accent } else { p.icon.alpha(0.45) })
                .cursor(Cursor::Pointer)
                .motion(motion::SNAPPY)
                .on_press(move |s: &mut State| s.select_memo(i)),
        );
    }

    let memo_text = s.memo_edit.text.clone();
    let controls = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(dots)
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(icon_btn(
                    "memo-add",
                    &icons::PLUS,
                    14.0,
                    "新規メモ",
                    p.icon,
                    p,
                    |s, _| s.add_memo(),
                ))
                .child(icon_btn(
                    "memo-copy",
                    &icons::COPY,
                    13.0,
                    "メモをコピー",
                    p.icon,
                    p,
                    move |s, tx| {
                        s.commit_memo_editor();
                        if !memo_text.trim().is_empty() {
                            tx.copy_rich(ClipboardContent::new(memo_text.clone()));
                        }
                    },
                ))
                .child(icon_btn(
                    "memo-del",
                    &icons::TRASH,
                    13.0,
                    "メモを削除",
                    p.icon,
                    p,
                    |s, _| s.remove_active_memo(),
                )),
        );

    let editor = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(11.0)
        .radius(12.0)
        .continuous_corners()
        .gradient(p.plate_top, p.plate_bottom)
        .child(
            text_input(&s.memo_edit, TextStyle::new(12.5, 450.0))
                .key("memo-input")
                .label("Memo")
                .color(p.text)
                .w_full()
                .grow(1.0)
                .on_edit(|s: &mut State| &mut s.memo_edit),
        );

    col()
        .key("memo-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(controls)
        .child(editor)
}

fn pin_body(s: &State, p: Palette, handle: Arc<AppHandle<State>>) -> El {
    let h_pin = handle.clone();
    let h_pick = handle.clone();

    let actions = row()
        .w_full()
        .gap(8.0)
        .child(action_tile(
            "tool-topmost",
            &icons::LAYERS,
            "ウィンドウ最前面固定",
            s.pinned_window,
            p,
            move |_, _| spawn_toggle_topmost((*h_pin).clone()),
        ))
        .child(action_tile(
            "tool-eyedropper",
            &icons::EYEDROPPER,
            "スポイトで色取得",
            false,
            p,
            move |_, _| spawn_eyedropper((*h_pick).clone()),
        ));

    let swatches = if s.colors.is_empty() {
        empty_icon_well(&icons::EYEDROPPER, p)
    } else {
        let mut grid = col().w_full().grow(1.0).gap(8.0);
        for chunk in s.colors.chunks(3) {
            let mut r = row().w_full().grow(1.0).gap(8.0);
            for hex_code in chunk {
                let code = hex_code.clone();
                let swatch_color = c(hex_code);
                let h_sw = handle.clone();
                r = r.child(
                    row()
                        .key(format!("swatch-{hex_code}"))
                        .role("button")
                        .label("色を貼り付け")
                        .grow(1.0)
                        .h_full()
                        .center()
                        .radius(12.0)
                        .continuous_corners()
                        .gradient(p.plate_top, p.plate_bottom)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .motion(motion::SNAPPY)
                        .press_scale(0.93)
                        .press_motion(press_in(), press_out())
                        .on_hover_change(|s: &mut State, inside, _| {
                            if inside {
                                s.hover_hint = Some("色を貼り付け");
                            } else if s.hover_hint == Some("色を貼り付け") {
                                s.hover_hint = None;
                            }
                        })
                        .on_press_tx(move |_: &mut State, _| {
                            spawn_paste_text((*h_sw).clone(), code.clone());
                        })
                        .child(el().size(28.0, 28.0).radius(14.0).fill(swatch_color)),
                );
            }
            grid = grid.child(r);
        }
        grid
    };

    col()
        .key("pin-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(actions)
        .child(swatches)
}

fn update_banner(s: &State, p: Palette) -> Option<El> {
    let (label, fg, bg, ic, progress) = match &s.update_notice {
        UpdateNotice::Idle => return None,
        UpdateNotice::Checking => (
            "アップデート確認中...".to_owned(),
            p.accent,
            p.accent_soft,
            &icons::UPDATE,
            None,
        ),
        UpdateNotice::Downloading { version, percent } => (
            format!("{version} を更新中  {percent}%"),
            p.accent,
            p.accent_soft,
            &icons::UPDATE,
            Some(*percent),
        ),
        UpdateNotice::Restarting { version } => (
            format!("{version} を適用・再起動中..."),
            p.accent,
            p.accent_soft,
            &icons::UPDATE,
            Some(100),
        ),
        UpdateNotice::Updated { version } => (
            format!("{version} に更新しました"),
            c("#10b981"),
            c("#10b981").alpha(0.16),
            &icons::CHECK,
            None,
        ),
        UpdateNotice::UpToDate => (
            format!("最新です (v{})", updater::CURRENT_VERSION),
            c("#10b981"),
            c("#10b981").alpha(0.16),
            &icons::CHECK,
            None,
        ),
        UpdateNotice::Failed => (
            "更新に失敗しました".to_owned(),
            c("#ef4444"),
            c("#ef4444").alpha(0.16),
            &icons::CLOSE,
            None,
        ),
    };

    let mut strip = col()
        .key("update-banner")
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .radius(10.0)
        .continuous_corners()
        .fill(bg)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(icon(ic, 13.0).color(fg))
                .child(
                    text(label)
                        .font(TextStyle::new(11.5, 520.0))
                        .color(fg)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );

    if let Some(pct) = progress {
        let bar_w = 224.0 * (pct as f32 / 100.0).clamp(0.04, 1.0);
        strip = strip.child(
            el().w_full()
                .h(3.0)
                .radius(1.5)
                .fill(fg.alpha(0.22))
                .child(
                    el().key("update-bar")
                        .w(bar_w)
                        .h(3.0)
                        .radius(1.5)
                        .fill(fg)
                        .motion(motion::SNAPPY),
                ),
        );
    }

    Some(strip)
}

fn satellite_panel(s: &State, p: Palette, dark: bool, handle: Option<Arc<AppHandle<State>>>) -> El {
    let mut right_actions = row().gap(4.0).center_y();
    if let (Some(rel), Some(h_upd)) = (s.available_update.clone(), handle.clone()) {
        let url = rel.download_url.clone();
        let ver = rel.version.clone();
        let mut upd_btn = row()
            .key("btn-update")
            .role("button")
            .label("アップデート")
            .size(26.0, 26.0)
            .center()
            .radius(7.0)
            .continuous_corners()
            .fill(if s.updating { p.accent } else { p.accent_soft })
            .hover(p.accent.alpha(0.28))
            .cursor(Cursor::Pointer)
            .motion(motion::SNAPPY)
            .child(icon(&icons::UPDATE, 13.0).color(if s.updating {
                p.icon_accent_fg
            } else {
                p.accent
            }))
            .on_hover_change(|s: &mut State, inside, _| {
                if inside {
                    s.hover_hint = Some("アップデート");
                } else if s.hover_hint == Some("アップデート") {
                    s.hover_hint = None;
                }
            })
            .on_press(move |s: &mut State| {
                if !s.updating {
                    spawn_apply_update((*h_upd).clone(), ver.clone(), url.clone());
                }
            });
        if !s.updating {
            upd_btn = upd_btn.child(
                el().absolute(19.0, 4.0)
                    .size(4.5, 4.5)
                    .radius(2.25)
                    .fill(p.accent),
            );
        }
        right_actions = right_actions.child(upd_btn);
    }
    right_actions = right_actions
        .child(icon_btn(
            "btn-theme",
            &icons::THEME,
            13.0,
            "テーマ切替",
            p.icon,
            p,
            |s, _| s.cycle_theme(),
        ))
        .child(icon_btn(
            "btn-hide",
            &icons::CLOSE,
            13.0,
            "非表示",
            p.icon,
            p,
            |s, tx| {
                s.commit_memo_editor();
                tx.close_window();
            },
        ));

    // Minimal icon-only top bar: subtle hover-only hint in the quiet drag center (zero text at rest)
    let hint = s
        .hover_hint
        .or_else(|| s.hover_slot.map(slot_a11y_label));
    let mut drag_center = row().grow(1.0).h(26.0).px(8.0).center_y().window_drag();
    if let Some(hint_str) = hint {
        drag_center = drag_center.child(
            text(hint_str)
                .key(format!("hint-{hint_str}"))
                .font(TextStyle::new(11.0, 500.0))
                .color(p.text_2)
                .truncate()
                .transition(Transition::opacity().combined(Transition::blur(2.0)))
                .transition_motion(
                    Curve::tween(0.22, Easing::EASE_OUT),
                    Curve::tween(0.18, Easing::EASE_OUT),
                ),
        );
    }

    let header = row()
        .w_full()
        .center_y()
        .child(
            row()
                .size(26.0, 26.0)
                .center()
                .radius(8.0)
                .continuous_corners()
                .fill(p.accent_soft)
                .child(icon(slot_icon(s.active_slot), 14.0).color(p.accent)),
        )
        .child(drag_center)
        .child(right_actions);

    let body = match s.active_slot {
        Slot::History => history_body(s, p, handle),
        Slot::Transform => transform_body(s, p, handle),
        Slot::Capture => {
            if let Some(h) = handle {
                capture_body(s, p, h)
            } else {
                empty_icon_well(&icons::CAPTURE, p)
            }
        }
        Slot::Ocr => {
            if let Some(h) = handle {
                ocr_body(s, p, h)
            } else {
                empty_icon_well(&icons::OCR, p)
            }
        }
        Slot::Memo => memo_body(s, p),
        Slot::Pin => {
            if let Some(h) = handle {
                pin_body(s, p, h)
            } else {
                empty_icon_well(&icons::PIN, p)
            }
        }
    };

    let body_stage = el()
        .key(format!("slot-stage-{}", s.active_slot.index()))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .transition(slot_swap_transition())
        .transition_motion(
            Curve::tween(0.28, Easing::EASE_OUT),
            Curve::tween(0.22, Easing::EASE_OUT),
        )
        .child(body);

    let specular_top = el()
        .pin(Some(0.0), Some(18.0), None, Some(18.0))
        .h(1.5)
        .radius(1.0)
        .fill(p.specular);

    let mut panel = el()
        .key("satellite-panel")
        .w(272.0)
        .h(284.0)
        .radius(20.0)
        .continuous_corners()
        .clip_rounded(20.0)
        .transition(
            Transition::opacity()
                .combined(Transition::scale(0.96))
                .combined(Transition::blur(2.5)),
        )
        .transition_motion(
            Curve::tween(0.14, Easing::EASE_OUT),
            Curve::tween(0.11, Easing::EASE_OUT),
        )
        .box_shadow(Shadow::core_animation(0.0, 2.0, 10.0, p.shadow_contact))
        .box_shadow(Shadow::core_animation(0.0, 18.0, 42.0, p.shadow_ambient));

    if s.backdrop_rgba.is_some() {
        panel = panel.child(
            el().absolute(0.0, 0.0)
                .size(272.0, 284.0)
                .pixels_fit(&s.panel_lens_px, SurfaceFit::Fill),
        );
    } else {
        panel = panel
            .system_material(SystemMaterial::Glass)
            .gradient(p.glass_top, p.glass_bottom)
            .shader(prism_shader::panel_shader(dark))
            .child(specular_top);
    }

    panel.child(
        col()
            .w_full()
            .h_full()
            .padding(14.0)
            .gap(10.0)
            .child(header)
            .children(update_banner(s, p))
            .child(body_stage),
    )
}

pub fn view_with_handle(
    s: &State,
    cx: &mut Cx<State>,
    handle: Option<Arc<AppHandle<State>>>,
) -> El {
    let dark = if s.backdrop_rgba.is_some() {
        !s.panel_light_bg
    } else {
        s.theme.is_dark(cx.system_dark())
    };
    let mut p = Palette::for_theme(dark);
    // Boost floating card plate contrast slightly when panel straddles a bright/dark seam
    if s.backdrop_rgba.is_some() && (0.34..=0.66).contains(&s.panel_luma) {
        if dark {
            p.plate_top = Color::BLACK.alpha(0.50);
            p.plate_bottom = Color::BLACK.alpha(0.42);
            p.plate_2 = Color::BLACK.alpha(0.36);
        } else {
            p.plate_top = Color::WHITE.alpha(0.86);
            p.plate_bottom = Color::WHITE.alpha(0.78);
            p.plate_2 = Color::WHITE.alpha(0.70);
        }
    }

    let foreground = row()
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(24.0)
        .center()
        .child(satellite_panel(s, p, dark, handle))
        .child(radial_ring(s, p, dark));

    let mut root = el()
        .key("halo-root")
        .w_full()
        .h_full()
        .on_pointer_move_local(move |s: &mut State, ev, _| {
            let rx = ((ev.x - prism_optics::RING_X as f32) / 1.5).round() * 1.5;
            let ry = ((ev.y - prism_optics::RING_Y as f32) / 1.5).round() * 1.5;
            if s.ring_cursor != Some((rx, ry)) {
                s.ring_cursor = Some((rx, ry));
            }
        })
        .on_hover_change(move |s: &mut State, inside, _| {
            if !inside && s.ring_cursor.is_some() {
                s.ring_cursor = None;
            }
        });
    if s.show_demo_backdrop {
        root = root.child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(&s.backdrop_px, SurfaceFit::Fill),
        );
    }
    root.child(foreground)
}

#[cfg(test)]
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    view_with_handle(s, cx, None)
}
