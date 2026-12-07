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
use crate::prism_shader;
use crate::storage;
use crate::updater;
use crate::win_ops;

pub const RING_SIZE: f32 = 248.0;
const RING_CENTER: f32 = RING_SIZE * 0.5;
const RING_INNER: f32 = 42.0;
const RING_OUTER: f32 = 104.0;
const RING_OUTER_ACTIVE: f32 = 112.0;
const RING_GAP_RAD: f32 = 0.065; // ~3.7 deg pure spacing gap, zero borders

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
                // macOS Control Center Matte Dark: calm satin translucency + crisp contrast
                glass_top: oklcha(0.21, 0.012, 255.0, 0.84),
                glass_bottom: oklcha(0.16, 0.010, 255.0, 0.88),
                specular: Color::WHITE.alpha(0.12),
                plate_top: Color::WHITE.alpha(0.11),
                plate_bottom: Color::WHITE.alpha(0.075),
                plate_2: Color::WHITE.alpha(0.06),
                hover: Color::WHITE.alpha(0.16),
                accent: oklcha(0.60, 0.18, 255.0, 0.96),
                accent_hi: oklcha(0.68, 0.16, 252.0, 0.98),
                accent_soft: oklcha(0.60, 0.18, 255.0, 0.22),
                sector: oklcha(0.21, 0.012, 255.0, 0.84),
                sector_hover: oklcha(0.29, 0.016, 255.0, 0.88),
                sector_rim: Color::WHITE.alpha(0.12),
                core: oklcha(0.15, 0.010, 255.0, 0.78),
                text: oklcha(0.97, 0.004, 255.0, 0.97),
                text_2: oklcha(0.76, 0.010, 255.0, 0.88),
                icon: oklcha(0.80, 0.010, 255.0, 0.88),
                icon_on: oklcha(0.98, 0.004, 255.0, 0.98),
                icon_accent_fg: Color::WHITE,
                shadow_ambient: Color::BLACK.alpha(0.48),
                shadow_contact: Color::BLACK.alpha(0.26),
            }
        } else {
            Self {
                // macOS Control Center Matte Light: creamy satin translucency + crisp ink contrast
                glass_top: oklcha(0.97, 0.006, 250.0, 0.86),
                glass_bottom: oklcha(0.93, 0.008, 250.0, 0.88),
                specular: Color::WHITE.alpha(0.60),
                plate_top: Color::WHITE.alpha(0.86),
                plate_bottom: Color::WHITE.alpha(0.76),
                plate_2: Color::WHITE.alpha(0.64),
                hover: Color::WHITE.alpha(0.94),
                accent: oklcha(0.55, 0.19, 258.0, 0.96),
                accent_hi: oklcha(0.63, 0.17, 254.0, 0.98),
                accent_soft: oklcha(0.55, 0.19, 258.0, 0.16),
                sector: oklcha(0.96, 0.006, 250.0, 0.86),
                sector_hover: Color::WHITE.alpha(0.95),
                sector_rim: Color::WHITE.alpha(0.44),
                core: oklcha(0.92, 0.008, 250.0, 0.82),
                text: oklcha(0.16, 0.014, 255.0, 0.96),
                text_2: oklcha(0.42, 0.014, 255.0, 0.90),
                icon: oklcha(0.38, 0.016, 255.0, 0.88),
                icon_on: oklcha(0.15, 0.014, 255.0, 0.98),
                icon_accent_fg: Color::WHITE,
                shadow_ambient: oklcha(0.22, 0.025, 255.0, 0.18),
                shadow_contact: oklcha(0.22, 0.025, 255.0, 0.09),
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

/// Builds a smooth annular sector polygon for radial slot `slot`.
fn sector_path(cx: f32, cy: f32, r_in: f32, r_out: f32, a0: f32, a1: f32) -> Path {
    const STEPS: usize = 24;
    let mut p = Path::new();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let a = a0 + (a1 - a0) * t;
        let pt = [cx + a.cos() * r_out, cy + a.sin() * r_out];
        p = if i == 0 { p.move_to(pt) } else { p.line_to(pt) };
    }
    for i in (0..=STEPS).rev() {
        let t = i as f32 / STEPS as f32;
        let a = a0 + (a1 - a0) * t;
        let pt = [cx + a.cos() * r_in, cy + a.sin() * r_in];
        p = p.line_to(pt);
    }
    p.close()
}

fn build_ring_shape(s: &State, p: Palette) -> Shape {
    let step = TAU / SLOT_COUNT as f32;
    let mut shape = Shape::new();

    // Soft ambient shadow silhouette under all 6 glass sectors
    for slot in Slot::ALL {
        let mid = slot.center_angle();
        let a0 = mid - step * 0.5 + RING_GAP_RAD * 0.5;
        let a1 = mid + step * 0.5 - RING_GAP_RAD * 0.5;
        let r_out = if s.active_slot == slot {
            RING_OUTER_ACTIVE
        } else {
            RING_OUTER
        };
        let shadow_path = sector_path(RING_CENTER, RING_CENTER + 4.5, RING_INNER, r_out, a0, a1);
        shape = shape.fill_path(&shadow_path, p.shadow_contact.alpha(0.45));
    }

    // Two-layer liquid blue optical glow behind the active sector
    let active_mid = -FRAC_PI_2 + s.active_slot.index() as f32 * step;
    let glow_outer = sector_path(
        RING_CENTER,
        RING_CENTER,
        RING_INNER - 3.0,
        RING_OUTER_ACTIVE + 8.0,
        active_mid - step * 0.5 + RING_GAP_RAD * 0.35,
        active_mid + step * 0.5 - RING_GAP_RAD * 0.35,
    );
    let glow_inner = sector_path(
        RING_CENTER,
        RING_CENTER,
        RING_INNER - 1.5,
        RING_OUTER_ACTIVE + 4.0,
        active_mid - step * 0.5 + RING_GAP_RAD * 0.45,
        active_mid + step * 0.5 - RING_GAP_RAD * 0.45,
    );
    shape = shape
        .fill_path(&glow_outer, p.accent.alpha(0.14))
        .fill_path(&glow_inner, p.accent.alpha(0.24));

    for slot in Slot::ALL {
        let mid = slot.center_angle();
        let a0 = mid - step * 0.5 + RING_GAP_RAD * 0.5;
        let a1 = mid + step * 0.5 - RING_GAP_RAD * 0.5;
        let is_active = s.active_slot == slot;
        let is_hover = s.hover_slot == Some(slot);

        let r_out = if is_active {
            RING_OUTER_ACTIVE
        } else if is_hover {
            RING_OUTER + 4.0
        } else {
            RING_OUTER
        };
        let fill = if is_active {
            p.accent
        } else if is_hover {
            p.sector_hover
        } else {
            p.sector
        };

        let path = sector_path(RING_CENTER, RING_CENTER, RING_INNER, r_out, a0, a1);
        shape = shape.fill_path(&path, fill);

        // Specular refractive rim sheen along the outer arc (no full border)
        let rim = sector_path(
            RING_CENTER,
            RING_CENTER,
            r_out - 2.2,
            r_out,
            a0 + 0.025,
            a1 - 0.025,
        );
        shape = shape.fill_path(
            &rim,
            if is_active {
                Color::WHITE.alpha(0.32)
            } else {
                p.sector_rim
            },
        );
    }

    shape.view_box(RING_SIZE, RING_SIZE)
}

/// Lightweight GPU-only active/hover highlight layered over the refracted glass ring
/// so hovering and clicking do 0ms of CPU pixel work and 0 texture uploads.
fn build_ring_overlay(s: &State, p: Palette) -> Shape {
    let mut shape = Shape::new();
    let step = TAU / SLOT_COUNT as f32;

    for slot in Slot::ALL {
        let is_active = s.active_slot == slot;
        let is_hover = s.hover_slot == Some(slot);
        if !is_active && !is_hover {
            continue;
        }
        let mid = slot.center_angle();
        let a0 = mid - step * 0.5 + RING_GAP_RAD * 0.5;
        let a1 = mid + step * 0.5 - RING_GAP_RAD * 0.5;
        let r_out = if is_active {
            RING_OUTER_ACTIVE
        } else {
            RING_OUTER + 3.0
        };
        let path = sector_path(RING_CENTER, RING_CENTER, RING_INNER, r_out, a0, a1);
        let fill = if is_active {
            p.accent.alpha(0.86)
        } else {
            p.hover
        };
        shape = shape.fill_path(&path, fill);

        let rim = sector_path(
            RING_CENTER,
            RING_CENTER,
            r_out - 2.0,
            r_out,
            a0 + 0.025,
            a1 - 0.025,
        );
        shape = shape.fill_path(
            &rim,
            if is_active {
                Color::WHITE.alpha(0.24)
            } else {
                p.sector_rim
            },
        );
    }

    shape.view_box(RING_SIZE, RING_SIZE)
}

fn radial_ring(s: &State, p: Palette, dark: bool) -> El {
    let mut ring = el()
        .key("radial-ring")
        .size(RING_SIZE, RING_SIZE)
        .cursor(Cursor::Pointer)
        .transition(
            Transition::opacity()
                .combined(Transition::scale(0.90))
                .combined(Transition::blur(6.0)),
        )
        .transition_motion(
            Curve::tween(0.28, Easing::EASE_OUT),
            Curve::tween(0.22, Easing::EASE_OUT),
        );

    if s.backdrop_rgba.is_some() {
        ring = ring
            .child(
                el().absolute(0.0, 0.0)
                    .size(RING_SIZE, RING_SIZE)
                    .pixels_fit(&s.ring_lens_px, SurfaceFit::Fill),
            )
            .child(
                canvas(build_ring_overlay(s, p))
                    .absolute(0.0, 0.0)
                    .size(RING_SIZE, RING_SIZE),
            );
    } else {
        ring = ring.child(
            canvas(build_ring_shape(s, p))
                .absolute(0.0, 0.0)
                .size(RING_SIZE, RING_SIZE)
                .shader(prism_shader::ring_shader(dark, s.active_slot.center_angle())),
        );
    }

    ring = ring
        .on_pointer_move_local(move |s: &mut State, ev, _| {
            let dx = ev.x - RING_CENTER;
            let dy = ev.y - RING_CENTER;
            let next = hit_test_ring(dx, dy, RING_INNER, RING_OUTER_ACTIVE + 6.0);
            if s.hover_slot != next {
                s.hover_slot = next;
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

    // Place 6 crisp icons at polar sector centers (zero text labels)
    for slot in Slot::ALL {
        let is_active = s.active_slot == slot;
        let is_hover = s.hover_slot == Some(slot);
        let mid = slot.center_angle();
        let r = if is_active {
            (RING_INNER + RING_OUTER_ACTIVE) * 0.5
        } else {
            (RING_INNER + RING_OUTER) * 0.5
        };
        let ix = RING_CENTER + mid.cos() * r - 11.0;
        let iy = RING_CENTER + mid.sin() * r - 11.0;
        let fg = if is_active {
            p.icon_accent_fg
        } else if is_hover {
            p.icon_on
        } else {
            p.icon
        };

        ring = ring.child(
            row()
                .key(format!("slot-{}", slot.index()))
                .role("button")
                .label(slot_a11y_label(slot))
                .absolute(ix, iy)
                .size(22.0, 22.0)
                .center()
                .cursor(Cursor::Pointer)
                .motion(Spring::new(0.82, 0.28))
                .press_scale(0.88)
                .press_motion(press_in(), press_out())
                .on_press_tx(move |s: &mut State, tx| {
                    s.commit_memo_editor();
                    s.active_slot = slot;
                    if slot == Slot::History {
                        sync_clipboard_now(tx);
                    }
                })
                .child(icon(slot_icon(slot), 19.0).color(fg)),
        );
    }

    // Center drag core: translucent floating hub (zero borders, drag anywhere inside)
    let core_d = 66.0;
    let core_pos = RING_CENTER - core_d * 0.5;
    ring = ring.child(
        row()
            .key("ring-core")
            .absolute(core_pos, core_pos)
            .size(core_d, core_d)
            .center()
            .radius(core_d * 0.5)
            .fill(p.core)
            .window_drag()
            .child(
                el().size(6.0, 6.0)
                    .radius(3.0)
                    .fill(if s.pinned_window { p.accent } else { p.icon.alpha(0.55) }),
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

fn spawn_capture(handle: AppHandle<State>, fullscreen: bool) {
    handle.update(|s, _| {
        s.capture_busy = true;
        s.hover_hint = None;
    });
    handle.hide();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(140));
        let filename = format!("halo-{}.png", storage::now_unix());
        let out = storage::captures_dir().join(filename);
        let result = if fullscreen {
            win_ops::capture_fullscreen(&out)
        } else {
            win_ops::capture_region(&out)
        };
        handle.update(move |s, _| {
            s.capture_busy = false;
            if let Some(path) = result {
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

fn spawn_toggle_topmost(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        if let Some(is_top) = win_ops::toggle_previous_window_topmost() {
            handle.update(move |s, _| s.pinned_window = is_top);
        }
    });
}

fn spawn_eyedropper(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        if let Some(hex_col) = win_ops::pick_cursor_color() {
            handle.update(move |s, tx| {
                s.add_color(hex_col.clone());
                tx.copy_rich(ClipboardContent::new(hex_col));
            });
        }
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
            let visual = if let Some(img) = s.thumbnail_for(&path) {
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
                    .on_press_tx(move |s: &mut State, tx| {
                        s.copied_id = Some(id);
                        let _ = tx.open_path(&path);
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
            let visual = if let Some(img) = s.thumbnail_for(&path) {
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
                .combined(Transition::scale(0.95))
                .combined(Transition::blur(5.0)),
        )
        .transition_motion(
            Curve::tween(0.26, Easing::EASE_OUT),
            Curve::tween(0.22, Easing::EASE_OUT),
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
    let dark = s.theme.is_dark(cx.system_dark());
    let p = Palette::for_theme(dark);

    let foreground = row()
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(24.0)
        .center()
        .child(satellite_panel(s, p, dark, handle))
        .child(radial_ring(s, p, dark));

    let mut root = el().key("halo-root").w_full().h_full();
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
