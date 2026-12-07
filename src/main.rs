#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;
mod model;
mod prism_optics;
mod prism_shader;
mod storage;
mod ui;
mod updater;
mod win_ops;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rune::{
    App, AppHandle, AppSpec, Key, KeyEvent, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
    WindowOptions,
};

use model::{Slot, State, ThemeMode, UpdateNotice};

static APP_HANDLE: OnceLock<Arc<AppHandle<State>>> = OnceLock::new();

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Escape | Key::Command('w') => {
            s.commit_memo_editor();
            tx.close_window();
            true
        }
        Key::Command('q') => {
            s.commit_memo_editor();
            tx.quit();
            true
        }
        Key::Command('t') => {
            s.cycle_theme();
            true
        }
        Key::Tab => {
            s.commit_memo_editor();
            s.active_slot = Slot::from_index(s.active_slot.index() + 1);
            true
        }
        _ => false,
    }
}

fn is_headless() -> bool {
    std::env::args().any(|a| {
        matches!(
            a.as_str(),
            "--snap"
                | "--tree"
                | "--script"
                | "--list-scenes"
                | "--list-windows"
                | "--trace"
                | "--strip"
                | "--video"
                | "--html"
                | "--desktop"
        )
    })
}

fn spawn_ring_cascade(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        // Wait briefly so the window is mapped & visibly shows reveal_step = 0 before cascading
        std::thread::sleep(std::time::Duration::from_millis(80));
        for step in 1..=(model::SLOT_COUNT as u8) {
            handle.update(move |s, _| {
                if s.reveal_step < step {
                    s.reveal_step = step;
                }
            });
            if step < model::SLOT_COUNT as u8 {
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
        }
    });
}

fn refresh_snapshot_while_hidden(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        if !handle.is_visible() {
            if let Some(mon) = win_ops::capture_desktop_snapshot() {
                handle.update(move |s, _| {
                    s.set_desktop_snapshot(mon);
                });
            }
        }
    });
}

fn toggle_window(handle: &AppHandle<State>) {
    if handle.is_visible() {
        handle.update(|s, _| {
            s.commit_memo_editor();
            s.reveal_step = 0;
        });
        handle.hide();
        refresh_snapshot_while_hidden(handle.clone());
    } else {
        // Capture monitor behind Halo before showing, then stagger-bloom the 6 rounded pebbles clockwise
        let h_open = handle.clone();
        std::thread::spawn(move || {
            let snap = win_ops::capture_desktop_snapshot();
            h_open.update(move |s, tx| {
                if let Some(mon) = snap {
                    s.set_desktop_snapshot(mon);
                }
                s.reveal_step = 0;
                ui::sync_clipboard_now(tx);
            });
            h_open.open();
            h_open.focus();
            spawn_ring_cascade(h_open);
        });
    }
}

fn spawn_update_check(handle: AppHandle<State>, delay_secs: u64, interactive: bool) {
    if interactive {
        handle.open();
        handle.focus();
        handle.update(|s, _| s.update_notice = UpdateNotice::Checking);
    }
    std::thread::spawn(move || {
        if delay_secs > 0 {
            std::thread::sleep(std::time::Duration::from_secs(delay_secs));
        }
        match updater::check_latest_release() {
            updater::UpdateCheck::Available(rel) => {
                let url = rel.download_url.clone();
                let ver = rel.version.clone();
                handle.update(move |s, _| {
                    s.available_update = Some(rel);
                    if !interactive {
                        s.update_notice = UpdateNotice::Idle;
                    }
                });
                if interactive {
                    ui::spawn_apply_update(handle, ver, url);
                }
            }
            updater::UpdateCheck::UpToDate => {
                if interactive {
                    handle.update(|s, _| s.update_notice = UpdateNotice::UpToDate);
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    handle.update(|s, _| {
                        if s.update_notice == UpdateNotice::UpToDate {
                            s.update_notice = UpdateNotice::Idle;
                        }
                    });
                }
            }
            updater::UpdateCheck::Failed => {
                if interactive {
                    handle.update(|s, _| s.update_notice = UpdateNotice::Failed);
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    handle.update(|s, _| {
                        if s.update_notice == UpdateNotice::Failed {
                            s.update_notice = UpdateNotice::Idle;
                        }
                    });
                }
            }
        }
    });
}

/// 44x44 6-sector radial ring glyph with vibrant blue top sector for the system tray.
fn tray_icon() -> TrayIcon {
    const SIZE: u32 = 44;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32) * 0.5;
    let step = std::f32::consts::TAU / 6.0;
    let half_gap = 0.11_f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let r = dx.hypot(dy);
            let idx = ((y * SIZE + x) * 4) as usize;

            if r <= 3.2 {
                pixels[idx..idx + 4].copy_from_slice(&[96, 165, 250, 245]);
                continue;
            }
            let mut angle = dy.atan2(dx) + std::f32::consts::FRAC_PI_2 + step * 0.5;
            while angle < 0.0 {
                angle += std::f32::consts::TAU;
            }
            let sector = ((angle / step).floor() as usize) % 6;
            let local = angle - (sector as f32) * step;
            let in_sector = local > half_gap && local < (step - half_gap);
            let outer = if sector == 0 { 19.5 } else { 17.8 };
            if in_sector && (9.2..=outer).contains(&r) {
                if sector == 0 {
                    pixels[idx..idx + 4].copy_from_slice(&[59, 130, 246, 255]);
                } else {
                    pixels[idx..idx + 4].copy_from_slice(&[236, 240, 248, 228]);
                }
            }
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels)
}

fn tray_menu() -> Vec<TrayItem> {
    vec![
        TrayItem::action("toggle", "Show / Hide (Middle Hold / Alt+Shift+H)"),
        TrayItem::action("mouse", "Toggle Mouse Trigger"),
        TrayItem::action("theme", "Switch Theme"),
        TrayItem::Separator,
        TrayItem::action("update", format!("Check for Updates (v{})", updater::CURRENT_VERSION)),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit"),
    ]
}

fn init_state() -> State {
    if is_headless() {
        State::new_in_memory()
    } else {
        State::load_persisted()
    }
}

fn render_view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    ui::view_with_handle(s, cx, APP_HANDLE.get().cloned())
}

fn main() {
    #[cfg(target_os = "macos")]
    rune::prewarm_gpu();

    let headless = is_headless();
    let spec = AppSpec::<State> {
        setup: Some(|s, waker| s.init_image_cache(waker)),
        on_key: Some(on_key),
        scenes: &[
            ("history-dark", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::History;
                s.refresh_lens_textures(true);
            }),
            ("history-light", |s| {
                s.theme = ThemeMode::Light;
                s.populate_demo();
                s.active_slot = Slot::History;
                s.refresh_lens_textures(false);
            }),
            ("transform", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Transform;
                s.refresh_lens_textures(true);
            }),
            ("memo", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Memo;
                s.refresh_lens_textures(true);
            }),
            ("pin", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Pin;
                s.refresh_lens_textures(true);
            }),
            ("ocr", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Ocr;
                s.refresh_lens_textures(true);
            }),
        ],
        ..AppSpec::new("Halo", (584.0, 336.0), init_state, render_view)
    };

    let mut app = App::new(spec)
        .window_options(WindowOptions {
            borderless: true,
            transparent: true,
            always_on_top: true,
            ..Default::default()
        })
        .keep_running();

    let _ = APP_HANDLE.set(Arc::new(app.handle()));

    app = app.on_window(move |win| {
        win.set_always_on_top(true);
    });

    if !headless {
        // Pre-warm optical LUTs and persistent backdrop worker in the background,
        // and capture initial desktop snapshot + cascade bloom if launched normally (not --updated).
        let is_updated_launch = std::env::args().any(|a| a == "--updated");
        let h_boot = app.handle();
        std::thread::spawn(move || {
            prism_optics::prewarm_luts();
            win_ops::prewarm_backdrop_capturer();
            if !is_updated_launch && h_boot.is_visible() {
                h_boot.hide();
                std::thread::sleep(std::time::Duration::from_millis(35));
                let snap = win_ops::capture_desktop_snapshot();
                h_boot.update(move |s, _| {
                    if let Some(mon) = snap {
                        s.set_desktop_snapshot(mon);
                    }
                    s.reveal_step = 0;
                });
                h_boot.open();
                h_boot.focus();
                spawn_ring_cascade(h_boot.clone());
            }
            ui::preload_thumbnails(h_boot);
        });

        let handle_for_shortcut = app.handle();
        let _ = app.handle().register_shortcut_named(
            "alt+shift+h".parse().expect("valid shortcut"),
            "toggle-halo",
            "Show or hide Halo",
            move |_, _| toggle_window(&handle_for_shortcut),
        );

        // Background GitHub Releases update check 3s after launch
        spawn_update_check(app.handle(), 3, false);

        // If relaunched right after an auto-update, capture desktop snapshot and show confirmation banner
        if std::env::args().any(|a| a == "--updated") {
            let h_done = app.handle();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(250));
                h_done.hide();
                std::thread::sleep(std::time::Duration::from_millis(40));
                let snap = win_ops::capture_desktop_snapshot();
                h_done.update(move |s, _| {
                    if let Some(mon) = snap {
                        s.set_desktop_snapshot(mon);
                    }
                    s.reveal_step = 0;
                    s.update_notice = UpdateNotice::Updated {
                        version: format!("v{}", updater::CURRENT_VERSION),
                    };
                });
                h_done.open();
                h_done.focus();
                spawn_ring_cascade(h_done.clone());
                std::thread::sleep(std::time::Duration::from_secs(3));
                h_done.update(|s, _| {
                    if matches!(s.update_notice, UpdateNotice::Updated { .. }) {
                        s.update_notice = UpdateNotice::Idle;
                    }
                });
            });
        }
    }

    // Mouse-only summon & click-outside auto-hide watcher
    let mouse_enabled = Arc::new(AtomicBool::new(true));
    let _mouse_watcher = if !headless {
        let h_mouse = app.handle();
        win_ops::MouseWatcher::start(mouse_enabled.clone(), move |sig| match sig {
            win_ops::MouseSignal::Toggle => toggle_window(&h_mouse),
            win_ops::MouseSignal::ChargeStart => {
                // Open IMMEDIATELY (0ms wait!) with petal #1 so the user sees 1->2->3->4->5->6 bloom live while holding
                h_mouse.update(|s, tx| {
                    s.reveal_step = 1;
                    ui::sync_clipboard_now(tx);
                });
                h_mouse.open();
                h_mouse.focus();
                ui::sync_clipboard_image_async(h_mouse.clone());
            }
            win_ops::MouseSignal::ChargeStep(step) => {
                h_mouse.update(move |s, _| {
                    if s.reveal_step < step {
                        s.reveal_step = step;
                    }
                });
            }
            win_ops::MouseSignal::ChargeCancel => {
                if h_mouse.is_visible() {
                    h_mouse.update(|s, _| {
                        s.hover_slot = None;
                        s.ring_cursor = None;
                        s.hover_hint = None;
                        s.reveal_step = 0;
                    });
                    h_mouse.hide();
                    refresh_snapshot_while_hidden(h_mouse.clone());
                }
            }
            win_ops::MouseSignal::Moved { x, y, w, h } => {
                h_mouse.update(move |s, _| {
                    s.update_backdrop_for_window_rect(x, y, w, h);
                });
            }
            win_ops::MouseSignal::ClickOutside => {
                if h_mouse.is_visible() {
                    let h_hide = h_mouse.clone();
                    h_mouse.update(move |s, _| {
                        if s.updating || s.update_notice == UpdateNotice::Checking {
                            return;
                        }
                        s.hover_slot = None;
                        s.ring_cursor = None;
                        s.hover_hint = None;
                        s.reveal_step = 0;
                        s.commit_memo_editor();
                        h_hide.hide();
                        refresh_snapshot_while_hidden(h_hide.clone());
                    });
                }
            }
        })
    } else {
        None
    };

    let tray_slot: Arc<Mutex<Option<Tray>>> = Arc::new(Mutex::new(None));
    if !headless {
        let tray_handle = app.handle();
        let mouse_flag = mouse_enabled.clone();
        let spec = TraySpec::new("dev.rayd3v.halo", "Halo", tray_icon())
            .tooltip("Halo (Middle Hold / Alt+Shift+H)")
            .menu(tray_menu());
        if let Ok(tray) = Tray::new(spec, move |event| match event {
            TrayEvent::Activate { .. } => toggle_window(&tray_handle),
            TrayEvent::Menu(id) => match id.as_str() {
                "toggle" => toggle_window(&tray_handle),
                "mouse" => {
                    let prev = mouse_flag.load(Ordering::Relaxed);
                    mouse_flag.store(!prev, Ordering::Relaxed);
                }
                "theme" => tray_handle.update(|s, _| s.cycle_theme()),
                "update" => spawn_update_check(tray_handle.clone(), 0, true),
                "quit" => {
                    tray_handle.update(|s, _| s.commit_memo_editor());
                    tray_handle.quit();
                }
                _ => {}
            },
            _ => {}
        }) {
            *tray_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(tray);
        }
    }

    app.run();
    win_ops::shutdown_backdrop_capturer();
    drop(_mouse_watcher);
    drop(tray_slot.lock().unwrap_or_else(|e| e.into_inner()).take());
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{TransformOp, apply_transform, hit_test_ring};
    use rune::{Env, Runtime};

    #[test]
    fn radial_polar_hit_testing_maps_all_six_slots() {
        assert_eq!(hit_test_ring(0.0, -70.0, 42.0, 112.0), Some(Slot::History));
        assert_eq!(hit_test_ring(60.0, -35.0, 42.0, 112.0), Some(Slot::Transform));
        assert_eq!(hit_test_ring(60.0, 35.0, 42.0, 112.0), Some(Slot::Capture));
        assert_eq!(hit_test_ring(0.0, 70.0, 42.0, 112.0), Some(Slot::Ocr));
        assert_eq!(hit_test_ring(-60.0, 35.0, 42.0, 112.0), Some(Slot::Memo));
        assert_eq!(hit_test_ring(-60.0, -35.0, 42.0, 112.0), Some(Slot::Pin));
        assert_eq!(hit_test_ring(0.0, 0.0, 42.0, 112.0), None);
        assert_eq!(hit_test_ring(140.0, 0.0, 42.0, 112.0), None);
    }

    #[test]
    fn text_transforms_work_without_external_deps() {
        assert_eq!(
            apply_transform("  a \n\n b \r\n c ", TransformOp::JoinLines),
            "a b c"
        );
        assert_eq!(
            apply_transform("{\"a\":1}", TransformOp::JsonPretty),
            "{\n  \"a\": 1\n}"
        );
        assert_eq!(
            apply_transform("hello%20world%21", TransformOp::UrlDecode),
            "hello world!"
        );
        assert_eq!(
            apply_transform("x\ny\nx\nz\ny", TransformOp::DedupLines),
            "x\ny\nz"
        );
    }

    #[test]
    fn semver_update_comparison_handles_v_prefix() {
        assert!(updater::is_newer("0.1.0", "v0.2.0"));
        assert!(updater::is_newer("0.2.0", "v0.2.1"));
        assert!(updater::is_newer("0.9.9", "v1.0.0"));
        assert!(!updater::is_newer("0.2.0", "v0.2.0"));
        assert!(!updater::is_newer("0.2.0", "v0.1.9"));
    }

    #[test]
    fn clicking_radial_slot_switches_satellite_panel() {
        let mut s = State::new_in_memory();
        s.populate_demo();
        let mut rt = Runtime::new(s, ui::view, (584.0, 336.0), Env::new(true, 2.0));
        rt.frame(0.0);
        assert_eq!(rt.state.active_slot, Slot::History);

        let (mx, my) = rt.find("slot-4").expect("memo slot icon");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_slot, Slot::Memo);
        assert!(rt.find("memo-body").is_some());
    }
}
