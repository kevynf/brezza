use rune::Icon;

macro_rules! icon {
    ($name:literal, $body:literal) => {
        Icon {
            name: concat!("lucide-", $name),
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>",
            ),
        }
    };
}

pub(super) static CLOUD: Icon = icon!(
    "cloud",
    r#"<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>"#
);

pub(super) static TAG: Icon = icon!(
    "tag",
    r#"<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/>"#
);

pub(super) static FILE_CHECK: Icon = icon!(
    "file-check",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="m9 15 2 2 4-4"/>"#
);

pub(super) static FILE_PEN: Icon = icon!(
    "file-pen",
    r#"<path d="M12.659 22H18a2 2 0 0 0 2-2V8a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 14 2H6a2 2 0 0 0-2 2v9.34"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10.378 12.622a1 1 0 0 1 3 3.003L8.36 20.637a2 2 0 0 1-.854.506l-2.867.837a.5.5 0 0 1-.62-.62l.836-2.869a2 2 0 0 1 .506-.853z"/>"#
);

pub(super) static FILE_QUESTION: Icon = icon!(
    "file-question-mark",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M9 9.5a3 2.5 0 016 0c0 2-2 2-3 3.5"/><path d="M12 17h.01"/>"#
);

pub(super) static FILE_PLUS: Icon = icon!(
    "file-plus",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" /><path d="M14 2v5a1 1 0 0 0 1 1h5" /><path d="M9 15h6" /><path d="M12 18v-6" />"#
);

pub(super) static FILE_MINUS: Icon = icon!(
    "file-minus",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" /><path d="M14 2v5a1 1 0 0 0 1 1h5" /><path d="M9 15h6" />"#
);

pub(super) static CIRCLE_ALERT: Icon = icon!(
    "circle-alert",
    r#"<circle cx="12" cy="12" r="10" /><line x1="12" x2="12" y1="8" y2="12" /><line x1="12" x2="12.01" y1="16" y2="16" />"#
);

pub(super) static SQUARE_ARROW_OUT_UP_RIGHT: Icon = icon!(
    "square-arrow-out-up-right",
    r#"<path d="M21 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h6" /><path d="m21 3-9 9" /><path d="M15 3h6v6" />"#
);

pub(super) static UNDO_2: Icon = icon!(
    "undo-2",
    r#"<path d="M9 14 4 9l5-5" /><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11" />"#
);

pub(super) static TRASH_2: Icon = icon!(
    "trash-2",
    r#"<path d="M10 11v6" /><path d="M14 11v6" /><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" /><path d="M3 6h18" /><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />"#
);

pub(super) static LIST: Icon = icon!(
    "list",
    r#"<path d="M3 5h.01" /><path d="M3 12h.01" /><path d="M3 19h.01" /><path d="M8 5h13" /><path d="M8 12h13" /><path d="M8 19h13" />"#
);

pub(super) static LIST_TREE: Icon = icon!(
    "list-tree",
    r#"<path d="M8 5h13" /><path d="M13 12h8" /><path d="M13 19h8" /><path d="M3 10a2 2 0 0 0 2 2h3" /><path d="M3 5v12a2 2 0 0 0 2 2h3" />"#
);

pub(super) static FOLD_VERTICAL: Icon = icon!(
    "fold-vertical",
    r#"<path d="M12 22v-6" /><path d="M12 8V2" /><path d="M4 12H2" /><path d="M10 12H8" /><path d="M16 12h-2" /><path d="M22 12h-2" /><path d="m15 19-3-3-3 3" /><path d="m15 5-3 3-3-3" />"#
);

pub(super) static UNFOLD_VERTICAL: Icon = icon!(
    "unfold-vertical",
    r#"<path d="M12 22v-6" /><path d="M12 8V2" /><path d="M4 12H2" /><path d="M10 12H8" /><path d="M16 12h-2" /><path d="M22 12h-2" /><path d="m15 19-3 3-3-3" /><path d="m15 5-3-3-3 3" />"#
);

pub(super) static ARROW_DOWN_TO_LINE: Icon = icon!(
    "arrow-down-to-line",
    r#"<path d="M12 17V3" /><path d="m6 11 6 6 6-6" /><path d="M19 21H5" />"#
);

pub(super) static ARROW_UP_FROM_LINE: Icon = icon!(
    "arrow-up-from-line",
    r#"<path d="m18 9-6-6-6 6" /><path d="M12 3v14" /><path d="M5 21h14" />"#
);

pub(super) static GIT_BRANCH: Icon = icon!(
    "git-branch",
    r#"<path d="M15 6a9 9 0 0 0-9 9V3" /><circle cx="18" cy="6" r="3" /><circle cx="6" cy="18" r="3" />"#
);

pub(super) static GIT_MERGE: Icon = icon!(
    "git-merge",
    r#"<circle cx="18" cy="18" r="3" /><circle cx="6" cy="6" r="3" /><path d="M6 21V9a9 9 0 0 0 9 9" />"#
);

pub(super) static MAIL: Icon = icon!(
    "mail",
    r#"<path d="m22 7-8.991 5.727a2 2 0 0 1-2.009 0L2 7" /><rect x="2" y="4" width="20" height="16" rx="2" />"#
);

pub(super) static WRAP_TEXT: Icon = icon!(
    "wrap-text",
    r#"<path d="m16 16-3 3 3 3" /><path d="M3 12h14.5a1 1 0 0 1 0 7H13" /><path d="M3 19h6" /><path d="M3 5h18" />"#
);

pub(super) static ROWS_3: Icon = icon!(
    "rows-3",
    r#"<rect width="18" height="18" x="3" y="3" rx="2" /><path d="M21 9H3" /><path d="M21 15H3" />"#
);

pub(super) static COLUMNS_2: Icon = icon!(
    "columns-2",
    r#"<rect width="18" height="18" x="3" y="3" rx="2" /><path d="M12 3v18" />"#
);

pub(super) static ARCHIVE: Icon = icon!(
    "archive",
    r#"<rect width="20" height="5" x="2" y="3" rx="1" /><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8" /><path d="M10 12h4" />"#
);

pub(super) static CHECK: Icon = icon!("check", r#"<path d="M20 6 9 17l-5-5" />"#);

pub(super) static CHEVRON_DOWN: Icon = icon!("chevron-down", r#"<path d="m6 9 6 6 6-6" />"#);

pub(super) static CHEVRON_RIGHT: Icon = icon!("chevron-right", r#"<path d="m9 18 6-6-6-6" />"#);

pub(super) static CHEVRON_UP: Icon = icon!("chevron-up", r#"<path d="m18 15-6-6-6 6" />"#);

pub(super) static CIRCLE_X: Icon = icon!(
    "circle-x",
    r#"<circle cx="12" cy="12" r="10" /><path d="m15 9-6 6" /><path d="m9 9 6 6" />"#
);

pub(super) static COPY: Icon = icon!(
    "copy",
    r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2" /><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />"#
);

pub(super) static EYE: Icon = icon!(
    "eye",
    r#"<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" /><circle cx="12" cy="12" r="3" />"#
);

pub(super) static EYE_OFF: Icon = icon!(
    "eye-off",
    r#"<path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49" /><path d="M14.084 14.158a3 3 0 0 1-4.242-4.242" /><path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143" /><path d="m2 2 20 20" />"#
);

pub(super) static FILE: Icon = icon!(
    "file",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" /><path d="M14 2v5a1 1 0 0 0 1 1h5" />"#
);

pub(super) static FOLDER: Icon = icon!(
    "folder",
    r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />"#
);

pub(super) static FOLDER_GIT_2: Icon = icon!(
    "folder-git-2",
    r#"<path d="M18 19a5 5 0 0 1-5-5v8" /><path d="M9 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v5" /><circle cx="13" cy="12" r="2" /><circle cx="20" cy="19" r="2" />"#
);

pub(super) static FOLDER_OPEN: Icon = icon!(
    "folder-open",
    r#"<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2" />"#
);

pub(super) static GIT_COMMIT_HORIZONTAL: Icon = icon!(
    "git-commit-horizontal",
    r#"<circle cx="12" cy="12" r="3" /><line x1="3" x2="9" y1="12" y2="12" /><line x1="15" x2="21" y1="12" y2="12" />"#
);

pub(super) static HOUSE: Icon = icon!(
    "house",
    r#"<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8" /><path d="M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />"#
);

pub(super) static LOCK: Icon = icon!(
    "lock",
    r#"<rect width="18" height="11" x="3" y="11" rx="2" ry="2" /><path d="M7 11V7a5 5 0 0 1 10 0v4" />"#
);

pub(super) static MINUS: Icon = icon!("minus", r#"<path d="M5 12h14" />"#);

pub(super) static PANEL_LEFT: Icon = icon!(
    "panel-left",
    r#"<rect width="18" height="18" x="3" y="3" rx="2" /><path d="M9 3v18" />"#
);

pub(super) static PLUS: Icon = icon!("plus", r#"<path d="M5 12h14" /><path d="M12 5v14" />"#);

pub(super) static REFRESH_CW: Icon = icon!(
    "refresh-cw",
    r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" /><path d="M21 3v5h-5" /><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" /><path d="M8 16H3v5" />"#
);

pub(super) static SEARCH: Icon = icon!(
    "search",
    r#"<path d="m21 21-4.34-4.34" /><circle cx="11" cy="11" r="8" />"#
);

pub(super) static SETTINGS: Icon = icon!(
    "settings",
    r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915" /><circle cx="12" cy="12" r="3" />"#
);

pub(super) static MONITOR: Icon = icon!(
    "monitor",
    r#"<rect width="20" height="14" x="2" y="3" rx="2" /><line x1="8" x2="16" y1="21" y2="21" /><line x1="12" x2="12" y1="17" y2="21" />"#
);

pub(super) static SUN: Icon = icon!(
    "sun",
    r#"<circle cx="12" cy="12" r="4" /><path d="M12 2v2m0 16v2M4.93 4.93l1.42 1.42m11.3 11.3 1.42 1.42M2 12h2m16 0h2M4.93 19.07l1.42-1.42m11.3-11.3 1.42-1.42" />"#
);

pub(super) static MOON: Icon = icon!(
    "moon",
    r#"<path d="M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6.5 6.5 0 0 0 8.268 8.268c.344-.215.825-.003.803.401" />"#
);

pub(super) static X: Icon = icon!("x", r#"<path d="M18 6 6 18" /><path d="m6 6 12 12" />"#);

pub(super) static MOVE_HORIZONTAL: Icon = icon!(
    "move-horizontal",
    r#"<path d="m18 8 4 4-4 4" /><path d="M2 12h20" /><path d="m6 8-4 4 4 4" />"#
);

pub(super) static ELLIPSIS_VERTICAL: Icon = icon!(
    "ellipsis-vertical",
    r#"<circle cx="12" cy="12" r="1" /><circle cx="12" cy="5" r="1" /><circle cx="12" cy="19" r="1" />"#
);
