//! Built-in workspace icon markup and localized labels shared by Rust and TSX.

use nsh_icon_lucide::Lucide;

use super::ICON_FOLDER;

pub(crate) const BUILTIN_WORKSPACE_ICONS: &[&str] = &[
    "folder", "terminal", "rocket", "star", "bolt", "book", "cube", "heart",
];

const TERMINAL_ICON: &str = Lucide::Terminal.data_uri();
const ROCKET_ICON: &str = Lucide::Rocket.data_uri();
const STAR_ICON: &str = Lucide::Star.data_uri();
const BOLT_ICON: &str = Lucide::Zap.data_uri();
const BOOK_ICON: &str = Lucide::BookOpen.data_uri();
const CUBE_ICON: &str = Lucide::Box.data_uri();
const HEART_ICON: &str = Lucide::Heart.data_uri();

pub(crate) fn workspace_icon_markup(id: &str) -> Option<&'static str> {
    match id {
        "folder" => Some(ICON_FOLDER),
        "terminal" => Some(TERMINAL_ICON),
        "rocket" => Some(ROCKET_ICON),
        "star" => Some(STAR_ICON),
        "bolt" => Some(BOLT_ICON),
        "book" => Some(BOOK_ICON),
        "cube" => Some(CUBE_ICON),
        "heart" => Some(HEART_ICON),
        _ => None,
    }
}

pub(crate) fn workspace_icon_label(id: &str) -> (&'static str, &'static str) {
    match id {
        "terminal" => ("Terminal", "终端"),
        "rocket" => ("Rocket", "火箭"),
        "star" => ("Star", "星标"),
        "bolt" => ("Bolt", "闪电"),
        "book" => ("Book", "文档"),
        "cube" => ("Cube", "立方体"),
        "heart" => ("Heart", "爱心"),
        _ => ("Folder", "文件夹"),
    }
}
