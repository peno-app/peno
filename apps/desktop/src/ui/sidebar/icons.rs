//! Built-in workspace icons and their labels, drawn by `nsh-icon-lucide`.

use nsh_icon_lucide::Lucide;

pub(super) const FOLDER_ICON: &str = Lucide::Folder.data_uri();
pub(super) const TERMINAL_ICON: &str = Lucide::Terminal.data_uri();
pub(super) const ROCKET_ICON: &str = Lucide::Rocket.data_uri();
pub(super) const STAR_ICON: &str = Lucide::Star.data_uri();
pub(super) const BOLT_ICON: &str = Lucide::Zap.data_uri();
pub(super) const BOOK_ICON: &str = Lucide::BookOpen.data_uri();
pub(super) const CUBE_ICON: &str = Lucide::Box.data_uri();
pub(super) const HEART_ICON: &str = Lucide::Heart.data_uri();

pub(crate) fn builtin_icon_info(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "terminal" => ("Terminal", "终端", TERMINAL_ICON),
        "rocket" => ("Rocket", "火箭", ROCKET_ICON),
        "star" => ("Star", "星标", STAR_ICON),
        "bolt" => ("Bolt", "闪电", BOLT_ICON),
        "book" => ("Book", "文档", BOOK_ICON),
        "cube" => ("Cube", "立方体", CUBE_ICON),
        "heart" => ("Heart", "爱心", HEART_ICON),
        _ => ("Folder", "文件夹", FOLDER_ICON),
    }
}
