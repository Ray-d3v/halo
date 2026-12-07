use rune::Icon;

// --- 6 Radial Ring Slot Icons (textless, 1.75px stroke) ---

pub static HISTORY: Icon = Icon {
    name: "history",
    view: 24.0,
    body: r#"<rect x="8.5" y="3" width="7" height="3.2" rx="1" fill="none" stroke="currentColor" stroke-width="1.75"/><path d="M15.5 4.6H18a2 2 0 0 1 2 2v4.4M8.5 4.6H6a2 2 0 0 0-2 2v12.4a2 2 0 0 0 2 2h5.2" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/><circle cx="16.5" cy="16.5" r="4.5" fill="none" stroke="currentColor" stroke-width="1.75"/><path d="M16.5 14.3v2.2l1.6 1" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static TRANSFORM: Icon = Icon {
    name: "transform",
    view: 24.0,
    body: r#"<path d="M12 3.5 13.6 8.4 18.5 10l-4.9 1.6L12 16.5l-1.6-4.9L5.5 10l4.9-1.6L12 3.5Z" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linejoin="round"/><path d="M18.5 15.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8.8-2.2Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

pub static CAPTURE: Icon = Icon {
    name: "capture",
    view: 24.0,
    body: r#"<path d="M4 8.5V6a2 2 0 0 1 2-2h2.5M15.5 4H18a2 2 0 0 1 2 2v2.5M20 15.5V18a2 2 0 0 1-2 2h-2.5M8.5 20H6a2 2 0 0 1-2-2v-2.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="12" cy="12" r="3.4" fill="none" stroke="currentColor" stroke-width="1.75"/>"#,
};

pub static OCR: Icon = Icon {
    name: "ocr",
    view: 24.0,
    body: r#"<path d="M4 8.5V6a2 2 0 0 1 2-2h2.5M15.5 4H18a2 2 0 0 1 2 2v2.5M20 15.5V18a2 2 0 0 1-2 2h-2.5M8.5 20H6a2 2 0 0 1-2-2v-2.5" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/><path d="M8.5 16 12 7.5 15.5 16M9.7 13.3h4.6" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static MEMO: Icon = Icon {
    name: "memo",
    view: 24.0,
    body: r#"<path d="M14 4H6.5A2.5 2.5 0 0 0 4 6.5v11A2.5 2.5 0 0 0 6.5 20h11a2.5 2.5 0 0 0 2.5-2.5V10" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/><path d="M18.5 3.8a1.9 1.9 0 0 1 2.7 2.7L12.5 15.2l-3.5.8.8-3.5 8.7-8.7Z" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linejoin="round"/>"#,
};

pub static PIN: Icon = Icon {
    name: "pin",
    view: 24.0,
    body: r#"<path d="M12 16.5v5M9 10.6a2 2 0 0 1-1.1 1.8l-1.7.85A2 2 0 0 0 5 15v.8a.9.9 0 0 0 .9.9h12.2a.9.9 0 0 0 .9-.9V15a2 2 0 0 0-1.2-1.75l-1.7-.85A2 2 0 0 1 15 10.6V7a1 1 0 0 1 1-1 1.9 1.9 0 0 0 0-3.8H8A1.9 1.9 0 0 0 8 6a1 1 0 0 1 1 1z" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

// --- Secondary & Action Icons ---

pub static LINK: Icon = Icon {
    name: "link",
    view: 24.0,
    body: r#"<path d="M10 14a3.5 3.5 0 0 0 5 0l2.5-2.5a3.5 3.5 0 0 0-5-5L11 8M14 10a3.5 3.5 0 0 0-5 0L6.5 12.5a3.5 3.5 0 0 0 5 5L13 16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/>"#,
};

pub static TEXT: Icon = Icon {
    name: "text",
    view: 24.0,
    body: r#"<path d="M5 7.5h14M5 12h14M5 16.5h9" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/>"#,
};

pub static IMAGE: Icon = Icon {
    name: "image",
    view: 24.0,
    body: r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.75"/><circle cx="9" cy="9.5" r="1.4" fill="currentColor"/><path d="m5 17 4.5-4.5a1.5 1.5 0 0 1 2.1 0l2.2 2.2 1.6-1.6a1.5 1.5 0 0 1 2.1 0L20 15.6" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#,
};

pub static COPY: Icon = Icon {
    name: "copy",
    view: 24.0,
    body: r#"<rect x="9" y="9" width="10.5" height="10.5" rx="2" fill="none" stroke="currentColor" stroke-width="1.75"/><path d="M5.5 15H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v.5" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/>"#,
};

pub static CHECK: Icon = Icon {
    name: "check",
    view: 24.0,
    body: r#"<path d="m5 12.5 4.5 4.5L19 7.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static PLUS: Icon = Icon {
    name: "plus",
    view: 24.0,
    body: r#"<path d="M12 5v14M5 12h14" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round"/>"#,
};

pub static CLOSE: Icon = Icon {
    name: "close",
    view: 24.0,
    body: r#"<path d="M18 6 6 18M6 6l12 12" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round"/>"#,
};

pub static TRASH: Icon = Icon {
    name: "trash",
    view: 24.0,
    body: r#"<path d="M4.5 7h15M9.5 7V5a1.5 1.5 0 0 1 1.5-1.5h2A1.5 1.5 0 0 1 14.5 5v2M7 7l1 12.5a1.5 1.5 0 0 0 1.5 1.5h5a1.5 1.5 0 0 0 1.5-1.5L17 7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static JOIN_LINES: Icon = Icon {
    name: "join-lines",
    view: 24.0,
    body: r#"<path d="M4 12h16M8 7l-4 5 4 5M16 7l4 5-4 5" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static BRACES: Icon = Icon {
    name: "braces",
    view: 24.0,
    body: r#"<path d="M8.5 4.5c-1.8 0-2.5 1-2.5 2.5v2.8c0 1.2-.8 2.2-2 2.2 1.2 0 2 1 2 2.2V17c0 1.5.7 2.5 2.5 2.5M15.5 4.5c1.8 0 2.5 1 2.5 2.5v2.8c0 1.2.8 2.2 2 2.2-1.2 0-2 1-2 2.2V17c0 1.5-.7 2.5-2.5 2.5" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static PERCENT: Icon = Icon {
    name: "percent",
    view: 24.0,
    body: r#"<path d="M18.5 5.5 5.5 18.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="7.5" cy="7.5" r="2.2" fill="none" stroke="currentColor" stroke-width="1.75"/><circle cx="16.5" cy="16.5" r="2.2" fill="none" stroke="currentColor" stroke-width="1.75"/>"#,
};

pub static DEDUP: Icon = Icon {
    name: "dedup",
    view: 24.0,
    body: r#"<path d="M5 7h14M5 12h10M5 17h6M16.5 14.5l2 2 3-3.5" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static FULLSCREEN: Icon = Icon {
    name: "fullscreen",
    view: 24.0,
    body: r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.75"/><path d="M8.5 19h7" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/>"#,
};

pub static FOLDER: Icon = Icon {
    name: "folder",
    view: 24.0,
    body: r#"<path d="M3.5 7.5A2 2 0 0 1 5.5 5.5h4.2a2 2 0 0 1 1.4.6l1.3 1.3a2 2 0 0 0 1.4.6h4.7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-9.5Z" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linejoin="round"/>"#,
};

pub static EYEDROPPER: Icon = Icon {
    name: "eyedropper",
    view: 24.0,
    body: r#"<path d="m14.5 5.5 4 4M17.5 3.5a2.1 2.1 0 0 1 3 3l-2.5 2.5-4-4 2.5-2.5ZM14.5 8.5l-8.2 8.2-1.8 3.3 3.3-1.8 8.2-8.2" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static LAYERS: Icon = Icon {
    name: "layers",
    view: 24.0,
    body: r#"<rect x="4" y="4" width="11" height="11" rx="2.2" fill="none" stroke="currentColor" stroke-width="1.75"/><path d="M9 19.5h8.8a2.2 2.2 0 0 0 2.2-2.2V9" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/>"#,
};

pub static THEME: Icon = Icon {
    name: "theme",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="7.5" fill="none" stroke="currentColor" stroke-width="1.75"/><path d="M12 4.5a7.5 7.5 0 0 1 0 15V4.5Z" fill="currentColor"/>"#,
};

pub static UPDATE: Icon = Icon {
    name: "update",
    view: 24.0,
    body: r#"<path d="M12 4.5v10.5m0 0-4-4m4 4 4-4M5 19h14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
