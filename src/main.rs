#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;
mod model;
mod storage;
mod ui;
mod win_ops;

use std::sync::{Arc, Mutex, OnceLock};

use rune::{
    App, AppHandle, AppSpec, Key, KeyEvent, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
    WindowOptions,
};

use model::{Slot, State, ThemeMode};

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

fn toggle_window(handle: &AppHandle<State>) {
    if handle.is_visible() {
        handle.update(|s, _| s.commit_memo_editor());
        handle.hide();
    } else {
        handle.open();
        handle.focus();
        handle.update(|_, tx| ui::sync_clipboard_now(tx));
    }
}

/// Minimal 44x44 hollow ring glyph for the system tray.
fn tray_icon() -> TrayIcon {
    const SIZE: u32 = 44;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32) * 0.5;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let r = dx.hypot(dy);
            let alpha = if (10.5..=17.5).contains(&r) { 238u8 } else { 0u8 };
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[238, 240, 246, alpha]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels).template(true)
}

fn tray_menu() -> Vec<TrayItem> {
    vec![
        TrayItem::action("toggle", "Show / Hide (Alt+Shift+H)"),
        TrayItem::action("theme", "Switch Theme"),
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
            }),
            ("history-light", |s| {
                s.theme = ThemeMode::Light;
                s.populate_demo();
                s.active_slot = Slot::History;
            }),
            ("transform", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Transform;
            }),
            ("memo", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Memo;
            }),
            ("pin", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Pin;
            }),
            ("ocr", |s| {
                s.theme = ThemeMode::Dark;
                s.populate_demo();
                s.active_slot = Slot::Ocr;
            }),
        ],
        ..AppSpec::new("Halo", (584.0, 336.0), init_state, render_view)
    };

    let mut app = App::new(spec)
        .window_options(WindowOptions {
            borderless: true,
            transparent: true,
            always_on_top: true,
            min_size: Some((584.0, 336.0)),
            ..Default::default()
        })
        .keep_running();

    let _ = APP_HANDLE.set(Arc::new(app.handle()));

    app = app.on_window(move |win| {
        win.set_always_on_top(true);
    });

    if !headless {
        let handle_for_shortcut = app.handle();
        let _ = app.handle().register_shortcut_named(
            "alt+shift+h".parse().expect("valid shortcut"),
            "toggle-halo",
            "Show or hide Halo",
            move |_, _| toggle_window(&handle_for_shortcut),
        );
    }

    let tray_slot: Arc<Mutex<Option<Tray>>> = Arc::new(Mutex::new(None));
    if !headless {
        let tray_handle = app.handle();
        let spec = TraySpec::new("dev.rayd3v.halo", "Halo", tray_icon())
            .tooltip("Halo (Alt+Shift+H)")
            .menu(tray_menu());
        if let Ok(tray) = Tray::new(spec, move |event| match event {
            TrayEvent::Activate { .. } => toggle_window(&tray_handle),
            TrayEvent::Menu(id) => match id.as_str() {
                "toggle" => toggle_window(&tray_handle),
                "theme" => tray_handle.update(|s, _| s.cycle_theme()),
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
