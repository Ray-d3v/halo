use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};

use rune::{Image, ImageCache, Pixels, TextEdit, Waker};
use serde::{Deserialize, Serialize};

use crate::prism_optics;
use crate::storage::{self, PersistedData};
use crate::updater::ReleaseInfo;

pub const SLOT_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    History = 0,   // Top (12 o'clock)
    Transform = 1, // Top-Right (2 o'clock)
    Capture = 2,   // Bottom-Right (4 o'clock)
    Ocr = 3,       // Bottom (6 o'clock)
    Memo = 4,      // Bottom-Left (8 o'clock)
    Pin = 5,       // Top-Left (10 o'clock)
}

impl Slot {
    pub const ALL: [Slot; SLOT_COUNT] = [
        Slot::History,
        Slot::Transform,
        Slot::Capture,
        Slot::Ocr,
        Slot::Memo,
        Slot::Pin,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL[i % SLOT_COUNT]
    }

    /// Center angle in radians in screen y-down coordinates (0 = right, -PI/2 = top).
    pub fn center_angle(self) -> f32 {
        -FRAC_PI_2 + (self.index() as f32) * (TAU / SLOT_COUNT as f32)
    }
}

/// Maps local pointer coordinates relative to ring center `(dx, dy)` to a radial slot.
pub fn hit_test_ring(dx: f32, dy: f32, inner_r: f32, outer_r: f32) -> Option<Slot> {
    let dist = dx.hypot(dy);
    if dist < inner_r || dist > outer_r {
        return None;
    }
    let step = TAU / SLOT_COUNT as f32;
    // Shift so slot 0 (top, -PI/2) spans [-step/2, +step/2]
    let mut angle = dy.atan2(dx) + FRAC_PI_2 + step * 0.5;
    while angle < 0.0 {
        angle += TAU;
    }
    let idx = ((angle / step).floor() as usize) % SLOT_COUNT;
    Some(Slot::from_index(idx))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            ThemeMode::System => system_dark,
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipKind {
    Text,
    Link,
    Color,
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipItem {
    pub id: u64,
    pub kind: ClipKind,
    pub content: String,
    pub pinned: bool,
    pub created_at: u64,
}

impl ClipItem {
    pub fn single_line(&self) -> String {
        self.content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoItem {
    pub id: u64,
    pub body: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureItem {
    pub id: u64,
    pub path: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformOp {
    Plain,
    JoinLines,
    JsonPretty,
    UrlDecode,
    DedupLines,
    CompactSpace,
}

pub fn apply_transform(input: &str, op: TransformOp) -> String {
    match op {
        TransformOp::Plain => input.replace("\r\n", "\n").trim().to_owned(),
        TransformOp::JoinLines => input
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        TransformOp::JsonPretty => serde_json::from_str::<serde_json::Value>(input)
            .and_then(|v| serde_json::to_string_pretty(&v))
            .unwrap_or_else(|_| input.to_owned()),
        TransformOp::UrlDecode => percent_decode(input),
        TransformOp::DedupLines => {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for line in input.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
                    out.push(trimmed);
                }
            }
            out.join("\n")
        }
        TransformOp::CompactSpace => input.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn classify_text(s: &str) -> ClipKind {
    let t = s.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        ClipKind::Link
    } else if t.starts_with('#')
        && (t.len() == 7 || t.len() == 4)
        && t[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        ClipKind::Color
    } else {
        ClipKind::Text
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateNotice {
    #[default]
    Idle,
    Checking,
    Downloading {
        version: String,
        percent: u8,
    },
    Restarting {
        version: String,
    },
    Updated {
        version: String,
    },
    UpToDate,
    Failed,
}

pub struct State {
    pub active_slot: Slot,
    pub hover_slot: Option<Slot>,
    pub ring_cursor: Option<(f32, f32)>,
    pub reveal_step: u8,
    pub hover_hint: Option<&'static str>,
    pub theme: ThemeMode,
    pub clipboard: Vec<ClipItem>,
    pub memos: Vec<MemoItem>,
    pub active_memo: usize,
    pub memo_edit: TextEdit,
    pub captures: Vec<CaptureItem>,
    pub colors: Vec<String>,
    pub ocr_result: String,
    pub ocr_busy: bool,
    pub capture_busy: bool,
    pub pinned_window: bool,
    pub copied_id: Option<u64>,
    pub last_transform: Option<TransformOp>,
    pub available_update: Option<ReleaseInfo>,
    pub update_notice: UpdateNotice,
    pub updating: bool,
    pub persist: bool,
    pub backdrop_rgba: Option<Vec<u8>>,
    backdrop_blur: Option<Vec<u8>>,
    desktop_snapshot: Option<crate::win_ops::DesktopSnapshot>,
    pub show_demo_backdrop: bool,
    pub backdrop_px: Pixels,
    pub panel_lens_px: Pixels,
    pub sector_lens_px: [Pixels; SLOT_COUNT],
    pub core_lens_px: Pixels,
    pub panel_luma: f32,
    pub panel_light_bg: bool,
    pub sector_luma: [f32; SLOT_COUNT],
    pub sector_light_bg: [bool; SLOT_COUNT],
    pub core_luma: f32,
    pub core_light_bg: bool,
    last_lens_dark: Option<bool>,
    thumb_cache: std::collections::HashMap<String, Pixels>,
    image_cache: Option<ImageCache>,
    next_id: u64,
}

impl State {
    pub fn new_in_memory() -> Self {
        let mut s = Self {
            active_slot: Slot::History,
            hover_slot: None,
            ring_cursor: None,
            reveal_step: SLOT_COUNT as u8,
            hover_hint: None,
            theme: ThemeMode::System,
            clipboard: Vec::new(),
            memos: vec![MemoItem {
                id: 1,
                body: String::new(),
                updated_at: storage::now_unix(),
            }],
            active_memo: 0,
            memo_edit: TextEdit::new(""),
            captures: Vec::new(),
            colors: Vec::new(),
            ocr_result: String::new(),
            ocr_busy: false,
            capture_busy: false,
            pinned_window: false,
            copied_id: None,
            last_transform: None,
            available_update: None,
            update_notice: UpdateNotice::Idle,
            updating: false,
            persist: false,
            backdrop_rgba: None,
            backdrop_blur: None,
            desktop_snapshot: None,
            show_demo_backdrop: false,
            backdrop_px: Pixels::new(),
            panel_lens_px: Pixels::new(),
            sector_lens_px: std::array::from_fn(|_| Pixels::new()),
            core_lens_px: Pixels::new(),
            panel_luma: 0.15,
            panel_light_bg: false,
            sector_luma: [0.15; SLOT_COUNT],
            sector_light_bg: [false; SLOT_COUNT],
            core_luma: 0.15,
            core_light_bg: false,
            last_lens_dark: None,
            thumb_cache: std::collections::HashMap::new(),
            image_cache: None,
            next_id: 2,
        };
        s.sync_memo_editor();
        s
    }

    pub fn load_persisted() -> Self {
        let data = storage::load();
        let mut s = Self::new_in_memory();
        s.persist = true;
        s.theme = data.theme;
        s.clipboard = data.clipboard;
        if !data.memos.is_empty() {
            s.memos = data.memos;
        }
        s.captures = data.captures;
        s.colors = data.colors;
        s.next_id = s
            .clipboard
            .iter()
            .map(|c| c.id)
            .chain(s.memos.iter().map(|m| m.id))
            .chain(s.captures.iter().map(|c| c.id))
            .max()
            .unwrap_or(1)
            + 1;
        s.sync_memo_editor();
        s
    }

    pub fn init_image_cache(&mut self, waker: Waker) {
        self.image_cache = Some(ImageCache::new(waker));
    }

    pub fn set_thumb_rgba(&mut self, path: &Path, w: u32, h: u32, rgba: Vec<u8>) {
        if rgba.len() != (w * h * 4) as usize {
            return;
        }
        let key = path.to_string_lossy().into_owned();
        let px = self.thumb_cache.entry(key).or_insert_with(Pixels::new);
        px.set(w, h, rgba);
    }

    pub fn cached_thumb(&self, path: &Path) -> Option<&Pixels> {
        self.thumb_cache.get(path.to_string_lossy().as_ref())
    }

    pub fn thumbnail_for(&self, path: &Path) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let img = cache.file(path, 240.0, 2.0);
        if img.is_ready() { Some(img) } else { None }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn save_if_enabled(&self) {
        if !self.persist {
            return;
        }
        storage::save(&PersistedData {
            theme: self.theme,
            clipboard: self.clipboard.clone(),
            memos: self.memos.clone(),
            captures: self.captures.clone(),
            colors: self.colors.clone(),
        });
    }

    pub fn add_clip_text(&mut self, raw: String) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let kind = classify_text(trimmed);
        if let Some(pos) = self.clipboard.iter().position(|c| c.content == raw) {
            let mut item = self.clipboard.remove(pos);
            item.created_at = storage::now_unix();
            self.insert_clip_sorted(item);
        } else {
            let id = self.alloc_id();
            self.insert_clip_sorted(ClipItem {
                id,
                kind,
                content: raw,
                pinned: false,
                created_at: storage::now_unix(),
            });
            self.clipboard.truncate(50);
        }
        self.save_if_enabled();
    }

    pub fn add_capture(&mut self, path: PathBuf) {
        let path_str = path.to_string_lossy().into_owned();
        let cap_id = self.alloc_id();
        self.captures.insert(
            0,
            CaptureItem {
                id: cap_id,
                path: path_str.clone(),
                created_at: storage::now_unix(),
            },
        );
        self.captures.truncate(24);

        let clip_id = self.alloc_id();
        self.insert_clip_sorted(ClipItem {
            id: clip_id,
            kind: ClipKind::Image,
            content: path_str,
            pinned: false,
            created_at: storage::now_unix(),
        });
        self.save_if_enabled();
    }

    fn insert_clip_sorted(&mut self, item: ClipItem) {
        if item.pinned {
            self.clipboard.insert(0, item);
        } else {
            let pos = self
                .clipboard
                .iter()
                .position(|c| !c.pinned)
                .unwrap_or(self.clipboard.len());
            self.clipboard.insert(pos, item);
        }
    }

    pub fn toggle_clip_pin(&mut self, id: u64) {
        if let Some(pos) = self.clipboard.iter().position(|c| c.id == id) {
            let mut item = self.clipboard.remove(pos);
            item.pinned = !item.pinned;
            self.insert_clip_sorted(item);
            self.save_if_enabled();
        }
    }

    pub fn remove_clip(&mut self, id: u64) {
        self.clipboard.retain(|c| c.id != id);
        self.save_if_enabled();
    }

    pub fn latest_text_clip(&self) -> Option<&str> {
        self.clipboard
            .iter()
            .find(|c| c.kind != ClipKind::Image)
            .map(|c| c.content.as_str())
    }

    pub fn sync_memo_editor(&mut self) {
        if self.memos.is_empty() {
            let id = self.alloc_id();
            self.memos.push(MemoItem {
                id,
                body: String::new(),
                updated_at: storage::now_unix(),
            });
        }
        self.active_memo = self.active_memo.min(self.memos.len() - 1);
        self.memo_edit = TextEdit::new(&self.memos[self.active_memo].body);
    }

    pub fn commit_memo_editor(&mut self) {
        if let Some(m) = self.memos.get_mut(self.active_memo) {
            if m.body != self.memo_edit.text {
                m.body = self.memo_edit.text.clone();
                m.updated_at = storage::now_unix();
                self.save_if_enabled();
            }
        }
    }

    pub fn select_memo(&mut self, idx: usize) {
        self.commit_memo_editor();
        if idx < self.memos.len() {
            self.active_memo = idx;
            self.sync_memo_editor();
        }
    }

    pub fn add_memo(&mut self) {
        self.commit_memo_editor();
        if self.memos.len() >= 6 {
            return;
        }
        let id = self.alloc_id();
        self.memos.push(MemoItem {
            id,
            body: String::new(),
            updated_at: storage::now_unix(),
        });
        self.active_memo = self.memos.len() - 1;
        self.sync_memo_editor();
        self.save_if_enabled();
    }

    pub fn remove_active_memo(&mut self) {
        if self.memos.len() <= 1 {
            if let Some(m) = self.memos.first_mut() {
                m.body.clear();
            }
            self.sync_memo_editor();
            self.save_if_enabled();
            return;
        }
        self.memos.remove(self.active_memo);
        self.active_memo = self.active_memo.saturating_sub(1);
        self.sync_memo_editor();
        self.save_if_enabled();
    }

    pub fn add_color(&mut self, hex: String) {
        self.colors.retain(|c| !c.eq_ignore_ascii_case(&hex));
        self.colors.insert(0, hex.clone());
        self.colors.truncate(12);
        self.add_clip_text(hex);
    }

    pub fn set_desktop_snapshot(&mut self, snap: crate::win_ops::DesktopSnapshot) {
        let (wx, wy, ww, wh) = (snap.win_x, snap.win_y, snap.win_w, snap.win_h);
        let sliced = prism_optics::slice_desktop_region_bgra(
            &snap.bgra,
            snap.x,
            snap.y,
            snap.phys_w,
            snap.phys_h,
            snap.buf_w,
            snap.buf_h,
            wx,
            wy,
            ww,
            wh,
        );
        self.desktop_snapshot = Some(snap);
        if let Some(rgba) = sliced {
            self.set_backdrop(rgba, false);
        }
    }

    /// Updates refracted panel & ring live from the cached full-monitor snapshot in ~1ms
    /// as Halo is dragged across the screen (zero flicker, zero IPC).
    pub fn update_backdrop_for_window_rect(&mut self, wx: i32, wy: i32, ww: i32, wh: i32) {
        let Some(snap) = self.desktop_snapshot.as_ref() else {
            return;
        };
        if let Some(rgba) = prism_optics::slice_desktop_region_bgra(
            &snap.bgra,
            snap.x,
            snap.y,
            snap.phys_w,
            snap.phys_h,
            snap.buf_w,
            snap.buf_h,
            wx,
            wy,
            ww,
            wh,
        ) {
            self.set_backdrop(rgba, false);
        }
    }

    pub fn set_backdrop(&mut self, rgba: Vec<u8>, show_in_bg: bool) {
        if rgba.len() != prism_optics::WIN_W * prism_optics::WIN_H * 4 {
            return;
        }
        if show_in_bg {
            self.backdrop_px.set(
                prism_optics::WIN_W as u32,
                prism_optics::WIN_H as u32,
                rgba.clone(),
            );
        }
        let blur = prism_optics::fast_frosted_backdrop(&rgba);
        let luma = prism_optics::measure_backdrop_luma(&blur);
        let hyst = |prev: bool, v: f32| if prev { v >= 0.44 } else { v > 0.56 };
        self.panel_luma = luma.panel;
        self.panel_light_bg = hyst(self.panel_light_bg, luma.panel);
        for i in 0..SLOT_COUNT {
            self.sector_luma[i] = luma.sectors[i];
            self.sector_light_bg[i] = hyst(self.sector_light_bg[i], luma.sectors[i]);
        }
        self.core_luma = luma.core;
        self.core_light_bg = hyst(self.core_light_bg, luma.core);

        self.backdrop_blur = Some(blur);
        self.backdrop_rgba = Some(rgba);
        self.show_demo_backdrop = show_in_bg;
        self.last_lens_dark = None;
        let dark = self.theme.is_dark(true);
        self.refresh_lens_textures(dark);
    }

    pub fn refresh_lens_textures(&mut self, dark: bool) {
        let (Some(bg), Some(bg_blur)) =
            (self.backdrop_rgba.as_deref(), self.backdrop_blur.as_deref())
        else {
            return;
        };
        if self.last_lens_dark == Some(dark) {
            return;
        }
        let panel = prism_optics::render_panel_glass(bg, bg_blur, dark);
        self.panel_lens_px.set(
            prism_optics::PANEL_W as u32,
            prism_optics::PANEL_H as u32,
            panel,
        );
        let sectors = prism_optics::render_ring_sectors(bg, bg_blur, dark);
        for (i, tile) in sectors.into_iter().enumerate() {
            self.sector_lens_px[i].set(
                prism_optics::SECTOR_BOX as u32,
                prism_optics::SECTOR_BOX as u32,
                tile,
            );
        }
        let core = prism_optics::render_core_glass(bg, bg_blur);
        self.core_lens_px.set(
            prism_optics::CORE_BOX as u32,
            prism_optics::CORE_BOX as u32,
            core,
        );
        self.last_lens_dark = Some(dark);
    }

    pub fn cycle_theme(&mut self) {
        self.theme = self.theme.cycle();
        let dark = self.theme.is_dark(true);
        self.refresh_lens_textures(dark);
        self.save_if_enabled();
    }

    pub fn populate_demo(&mut self) {
        self.persist = false;
        self.set_backdrop(prism_optics::demo_backdrop_rgba(), true);
        self.clipboard = vec![
            ClipItem {
                id: 101,
                kind: ClipKind::Color,
                content: "#3B82F6".into(),
                pinned: true,
                created_at: 1,
            },
            ClipItem {
                id: 102,
                kind: ClipKind::Text,
                content: "cargo build --release --target x86_64-pc-windows-msvc".into(),
                pinned: false,
                created_at: 2,
            },
            ClipItem {
                id: 103,
                kind: ClipKind::Link,
                content: "https://github.com/anomalyco/rune".into(),
                pinned: false,
                created_at: 3,
            },
            ClipItem {
                id: 104,
                kind: ClipKind::Text,
                content: "{\"radial\":true,\"slots\":6,\"borders\":false}".into(),
                pinned: false,
                created_at: 4,
            },
        ];
        self.memos = vec![
            MemoItem {
                id: 201,
                body: "Zero borders.\nZero UI labels.\nPure geometry & spacing.".into(),
                updated_at: 1,
            },
            MemoItem {
                id: 202,
                body: "Alt+Shift+H -> flick -> done".into(),
                updated_at: 2,
            },
            MemoItem {
                id: 203,
                body: String::new(),
                updated_at: 3,
            },
        ];
        self.active_memo = 0;
        self.sync_memo_editor();
        self.ocr_result = "GPU-rendered radial ring\n0 frames at rest".into();
        self.colors = vec![
            "#3B82F6".into(),
            "#10B981".into(),
            "#F59E0B".into(),
            "#EF4444".into(),
            "#8B5CF6".into(),
            "#EC4899".into(),
        ];
        self.pinned_window = true;
    }
}
