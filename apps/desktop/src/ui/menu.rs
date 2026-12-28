//! Native application menu: command model, macOS menu bar installation and
//! command dispatch. Labels and check/enabled state follow the Store signals.

use nsh_core::desktop::MenuRole;
use nsh_core::element::desktop::{MenuItem, set_application_menu};
use nsh_core::platform::Os;
use nsh_core::prelude::*;

use super::Directory;
use crate::i18n::{LanguagePreference, chinese, reveal_label_en_zh};
use crate::state::{SessionStatus, SettingsTab, Store, ThemePreference};

/// Actions the application menu can run, shared with future shortcuts and the
/// in-app menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuCommand {
    NewSession,
    OpenFolder,
    SearchDirectory,
    Settings(SettingsTab),
    WorkspaceSettings,
    RevealWorkspace,
    ToggleCollapseAll,
    StopSession,
    RenameSession,
    RegenerateTitle,
    CopySessionId,
    DeleteSession,
    SetTheme(ThemePreference),
    SetLanguage(LanguagePreference),
}

/// Platform-neutral menu entry, built before binding handlers so tests can
/// inspect labels, shortcuts and state without an engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MenuEntry {
    Separator,
    Role(MenuRole),
    Item {
        command: Option<MenuCommand>,
        label: String,
        shortcut: Option<&'static str>,
        enabled: bool,
        checked: Option<bool>,
    },
    Submenu {
        label: String,
        items: Vec<MenuEntry>,
    },
}

/// Snapshot of the Store state that decides menu labels and item state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuState {
    pub chinese: bool,
    pub os: Option<Os>,
    pub has_workspace: bool,
    pub has_workspaces: bool,
    directory: Option<Directory>,
    pub has_session: bool,
    pub session_running: bool,
    pub title_pending: bool,
    pub has_provider_id: bool,
    pub any_workspace_expanded: bool,
    pub theme: ThemePreference,
    pub language: LanguagePreference,
}

impl MenuState {
    fn label(&self, en: &str, zh: &str) -> String {
        if self.chinese {
            zh.to_owned()
        } else {
            en.to_owned()
        }
    }

    fn reveal_label(&self) -> String {
        let (en, zh) = reveal_label_en_zh(self.os);
        self.label(en, zh)
    }

    fn item(
        &self,
        command: MenuCommand,
        en: &str,
        zh: &str,
        shortcut: Option<&'static str>,
        enabled: bool,
        checked: Option<bool>,
    ) -> MenuEntry {
        MenuEntry::Item {
            command: Some(command),
            label: self.label(en, zh),
            shortcut,
            enabled,
            checked,
        }
    }
}

/// Install the native application menu for the lifetime of the app.
pub(super) fn install(store: Store, directory: Memo<Option<Directory>>) {
    effect(move || {
        let state = capture(store, directory.get());
        let entries = model(&state, cfg!(target_os = "macos"));
        set_application_menu(to_menu_items(entries, store));
    });
}

fn capture(store: Store, directory: Option<Directory>) -> MenuState {
    let workspaces = store.workspaces_signal().get();
    let workspace = store.active_workspace();
    let session = store.active_session();
    let meta = session.map(|session| session.meta.get());
    let permission = session.and_then(|session| session.permission.get());
    let title_pending = session.is_some_and(|session| session.title_pending.get());
    let language = store.language_signal().get();
    let theme = store.theme_signal().get();
    MenuState {
        chinese: chinese(),
        os: try_os(),
        directory,
        has_workspace: workspace.is_some_and(|ws| ws.bot_owner.is_none()),
        has_workspaces: workspaces
            .iter()
            .any(|workspace| workspace.bot_owner.is_none()),
        has_session: meta.is_some(),
        session_running: meta.as_ref().is_some_and(|meta| {
            matches!(
                meta.status,
                SessionStatus::Running | SessionStatus::WaitingPermission
            )
        }) || permission.is_some(),
        title_pending,
        has_provider_id: meta.as_ref().is_some_and(|meta| meta.session_id.is_some()),
        any_workspace_expanded: workspaces
            .iter()
            .filter(|workspace| workspace.bot_owner.is_none())
            .any(|workspace| !workspace.collapsed.get()),
        theme,
        language,
    }
}

/// Build the application menu for the current state. `macos` selects the
/// platform layout: an app menu holding Settings, or a File menu doing so.
pub(crate) fn model(state: &MenuState, macos: bool) -> Vec<MenuEntry> {
    let mut menus = Vec::new();

    if macos {
        menus.push(MenuEntry::Submenu {
            label: "Peno".to_owned(),
            items: vec![
                MenuEntry::Role(MenuRole::About),
                state.item(
                    MenuCommand::Settings(SettingsTab::General),
                    "Settings…",
                    "设置…",
                    Some("mod+,"),
                    true,
                    None,
                ),
                MenuEntry::Separator,
                MenuEntry::Role(MenuRole::Hide),
                MenuEntry::Role(MenuRole::HideOthers),
                MenuEntry::Role(MenuRole::ShowAll),
                MenuEntry::Separator,
                MenuEntry::Role(MenuRole::Quit),
            ],
        });
    }

    let mut file = vec![
        state.item(
            MenuCommand::NewSession,
            "New Session",
            "新建会话",
            Some("mod+n"),
            state.has_workspace,
            None,
        ),
        state.item(
            MenuCommand::OpenFolder,
            "Open Folder…",
            "打开文件夹…",
            Some("mod+o"),
            true,
            None,
        ),
        state.item(
            MenuCommand::WorkspaceSettings,
            "Workspace Settings…",
            "工作区设置…",
            None,
            state.has_workspace,
            None,
        ),
    ];
    if !macos {
        file.push(MenuEntry::Separator);
        file.push(state.item(
            MenuCommand::Settings(SettingsTab::General),
            "Settings…",
            "设置…",
            Some("mod+,"),
            true,
            None,
        ));
        file.push(MenuEntry::Separator);
        file.push(MenuEntry::Role(MenuRole::Quit));
    }
    menus.push(MenuEntry::Submenu {
        label: state.label("File", "文件"),
        items: file,
    });

    menus.push(MenuEntry::Submenu {
        label: state.label("Session", "会话"),
        items: vec![
            state.item(
                MenuCommand::StopSession,
                "Stop",
                "停止",
                Some("mod+."),
                state.session_running,
                None,
            ),
            state.item(
                MenuCommand::RenameSession,
                "Rename Session",
                "重命名会话",
                None,
                state.has_session,
                None,
            ),
            state.item(
                MenuCommand::RegenerateTitle,
                "Regenerate Title",
                "重新生成标题",
                None,
                state.has_session && !state.title_pending,
                None,
            ),
            state.item(
                MenuCommand::CopySessionId,
                "Copy Session ID",
                "复制会话 ID",
                None,
                state.has_provider_id,
                None,
            ),
            MenuEntry::Separator,
            state.item(
                MenuCommand::DeleteSession,
                "Delete Session",
                "删除会话",
                None,
                state.has_session,
                None,
            ),
        ],
    });

    let collapse_label = if state.any_workspace_expanded {
        state.label("Collapse All Workspaces", "折叠全部工作区")
    } else {
        state.label("Expand All Workspaces", "展开全部工作区")
    };
    menus.push(MenuEntry::Submenu {
        label: state.label("Workspace", "工作区"),
        items: vec![
            state.item(
                MenuCommand::WorkspaceSettings,
                "Workspace Settings…",
                "工作区设置…",
                None,
                state.has_workspace,
                None,
            ),
            MenuEntry::Item {
                command: Some(MenuCommand::RevealWorkspace),
                label: state.reveal_label(),
                shortcut: None,
                enabled: state.has_workspace,
                checked: None,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                command: Some(MenuCommand::ToggleCollapseAll),
                label: collapse_label,
                shortcut: Some("mod+shift+e"),
                enabled: state.has_workspaces,
                checked: None,
            },
        ],
    });

    let theme_items = vec![
        state.item(
            MenuCommand::SetTheme(ThemePreference::System),
            "System",
            "跟随系统",
            None,
            true,
            Some(state.theme == ThemePreference::System),
        ),
        state.item(
            MenuCommand::SetTheme(ThemePreference::Light),
            "Light",
            "浅色",
            None,
            true,
            Some(state.theme == ThemePreference::Light),
        ),
        state.item(
            MenuCommand::SetTheme(ThemePreference::Dark),
            "Dark",
            "深色",
            None,
            true,
            Some(state.theme == ThemePreference::Dark),
        ),
    ];
    let language_items = vec![
        state.item(
            MenuCommand::SetLanguage(LanguagePreference::Auto),
            "Auto",
            "自动",
            None,
            true,
            Some(state.language == LanguagePreference::Auto),
        ),
        state.item(
            MenuCommand::SetLanguage(LanguagePreference::English),
            "English",
            "English",
            None,
            true,
            Some(state.language == LanguagePreference::English),
        ),
        state.item(
            MenuCommand::SetLanguage(LanguagePreference::Chinese),
            "简体中文",
            "简体中文",
            None,
            true,
            Some(state.language == LanguagePreference::Chinese),
        ),
    ];
    let (search_en, search_zh) = match state.directory {
        Some(Directory::Sessions) | None => ("Search Workspaces & Sessions…", "搜索工作区与会话…"),
        Some(Directory::Schedule) => ("Search Automations…", "搜索定时任务…"),
        Some(Directory::Bots) => ("Search Bots…", "搜索 Bot…"),
        Some(Directory::Usage) => ("Search Providers…", "搜索智能体…"),
    };
    menus.push(MenuEntry::Submenu {
        label: state.label("View", "视图"),
        items: vec![
            state.item(
                MenuCommand::SearchDirectory,
                search_en,
                search_zh,
                Some("mod+k"),
                true,
                None,
            ),
            MenuEntry::Separator,
            MenuEntry::Submenu {
                label: state.label("Theme", "主题"),
                items: theme_items,
            },
            MenuEntry::Submenu {
                label: state.label("Language", "语言"),
                items: language_items,
            },
        ],
    });

    menus
}

fn to_menu_items(entries: Vec<MenuEntry>, store: Store) -> Vec<MenuItem> {
    entries
        .into_iter()
        .map(|entry| match entry {
            MenuEntry::Separator => MenuItem::separator(),
            MenuEntry::Role(role) => MenuItem::role(role),
            MenuEntry::Submenu { label, items } => {
                MenuItem::submenu(label, to_menu_items(items, store))
            }
            MenuEntry::Item {
                command,
                label,
                shortcut,
                enabled,
                checked,
            } => {
                let mut item = MenuItem::new(label).disabled(!enabled);
                if let Some(shortcut) = shortcut {
                    item = item.shortcut(shortcut);
                }
                if let Some(checked) = checked {
                    item = item.checked(checked);
                }
                if let Some(command) = command {
                    item = item.on_select(move || dispatch(store, command));
                }
                item
            }
        })
        .collect()
}

fn dispatch(store: Store, command: MenuCommand) {
    match command {
        MenuCommand::NewSession => store.new_session(),
        MenuCommand::OpenFolder => store.open_folder_dialog(),
        MenuCommand::SearchDirectory => store.request_sidebar_search_focus(),
        MenuCommand::Settings(tab) => store.open_settings_at(tab),
        MenuCommand::WorkspaceSettings => {
            if let Some(workspace) = store.active_workspace() {
                store.open_workspace_settings(workspace.id);
            }
        }
        MenuCommand::RevealWorkspace => {
            if let Some(workspace) = store.active_workspace() {
                let path = workspace.path.get_untracked().to_string();
                spawn(async move {
                    let _ = reveal_path(path).await;
                });
            }
        }
        MenuCommand::ToggleCollapseAll => {
            let expanded = store.any_workspace_expanded();
            store.set_all_workspaces_collapsed(expanded);
        }
        MenuCommand::StopSession => store.stop_active(),
        MenuCommand::RenameSession => store.request_rename_active_session(),
        MenuCommand::RegenerateTitle => {
            if let Some(workspace) = store.active_workspace()
                && let Some(session) = store.active_session()
            {
                spawn(async move {
                    store.regenerate_session_title(workspace, session.id).await;
                });
            }
        }
        MenuCommand::CopySessionId => {
            if let Some(id) = store.active_session_id() {
                drop(set_clipboard_text(id));
            }
        }
        MenuCommand::DeleteSession => store.confirm_delete_active_session(),
        MenuCommand::SetTheme(theme) => store.set_theme(theme),
        MenuCommand::SetLanguage(language) => store.set_language(language),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::desktop::Shortcut;

    fn state() -> MenuState {
        MenuState {
            chinese: false,
            os: Some(Os::MacOs),
            has_workspace: false,
            has_workspaces: false,
            directory: Some(Directory::Sessions),
            has_session: false,
            session_running: false,
            title_pending: false,
            has_provider_id: false,
            any_workspace_expanded: false,
            theme: ThemePreference::System,
            language: LanguagePreference::Auto,
        }
    }

    fn entries(items: &[MenuEntry]) -> Vec<&MenuEntry> {
        let mut out = Vec::new();
        for item in items {
            out.push(item);
            if let MenuEntry::Submenu { items, .. } = item {
                out.extend(entries(items));
            }
        }
        out
    }

    fn find_item<'a>(items: &'a [MenuEntry], label: &str) -> &'a MenuEntry {
        entries(items)
            .into_iter()
            .find(|entry| matches!(entry, MenuEntry::Item { label: l, .. } if l == label))
            .unwrap_or_else(|| panic!("menu item {label:?} not found"))
    }

    #[test]
    fn macos_layout_puts_settings_in_app_menu() {
        let menus = model(&state(), true);
        let MenuEntry::Submenu { label, items } = &menus[0] else {
            panic!("first menu is a submenu");
        };
        assert_eq!(label, "Peno");
        let MenuEntry::Item {
            command, shortcut, ..
        } = find_item(items, "Settings…")
        else {
            panic!("settings item");
        };
        assert_eq!(*command, Some(MenuCommand::Settings(SettingsTab::General)));
        assert_eq!(*shortcut, Some("mod+,"));
        assert!(matches!(items[0], MenuEntry::Role(MenuRole::About)));
        assert!(matches!(
            items.last(),
            Some(MenuEntry::Role(MenuRole::Quit))
        ));

        let labels: Vec<&str> = menus
            .iter()
            .map(|entry| match entry {
                MenuEntry::Submenu { label, .. } => label.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(labels, ["Peno", "File", "Session", "Workspace", "View"]);
    }

    #[test]
    fn non_macos_layout_has_settings_in_file_menu() {
        let menus = model(&state(), false);
        let MenuEntry::Submenu { label, items } = &menus[0] else {
            panic!("first menu is a submenu");
        };
        assert_eq!(label, "File");
        find_item(items, "Settings…");
        assert!(matches!(
            items.last(),
            Some(MenuEntry::Role(MenuRole::Quit))
        ));
        assert_eq!(menus.len(), 4);
    }

    #[test]
    fn labels_and_checks_follow_language_and_preferences() {
        let mut state = state();
        state.chinese = true;
        state.theme = ThemePreference::Dark;
        state.language = LanguagePreference::Chinese;
        let menus = model(&state, true);
        find_item(&menus, "设置…");
        assert!(matches!(
            &menus[1],
            MenuEntry::Submenu { label, .. } if label == "文件"
        ));
        let MenuEntry::Item { checked, .. } = find_item(&menus, "深色") else {
            panic!("dark item");
        };
        assert_eq!(*checked, Some(true));
        let MenuEntry::Item { checked, .. } = find_item(&menus, "浅色") else {
            panic!("light item");
        };
        assert_eq!(*checked, Some(false));
        let MenuEntry::Item { checked, .. } = find_item(&menus, "简体中文") else {
            panic!("chinese item");
        };
        assert_eq!(*checked, Some(true));
    }

    #[test]
    fn item_state_reflects_session_and_workspace() {
        let empty = model(&state(), true);
        let MenuEntry::Item { enabled, .. } = find_item(&empty, "New Session") else {
            panic!("new session");
        };
        assert!(!enabled);
        let MenuEntry::Item { enabled, .. } = find_item(&empty, "Stop") else {
            panic!("stop");
        };
        assert!(!enabled);
        let MenuEntry::Item { enabled, .. } = find_item(&empty, "Copy Session ID") else {
            panic!("copy id");
        };
        assert!(!enabled);
        let MenuEntry::Item { label, enabled, .. } = find_item(&empty, "Expand All Workspaces")
        else {
            panic!("collapse label");
        };
        assert_eq!(label, "Expand All Workspaces");
        assert!(!enabled);

        let mut active = state();
        active.has_workspace = true;
        active.has_workspaces = true;
        active.has_session = true;
        active.session_running = true;
        active.has_provider_id = true;
        active.any_workspace_expanded = true;
        active.title_pending = true;
        let menus = model(&active, true);
        let MenuEntry::Item { enabled, .. } = find_item(&menus, "New Session") else {
            panic!("new session");
        };
        assert!(enabled);
        let MenuEntry::Item { enabled, .. } = find_item(&menus, "Stop") else {
            panic!("stop");
        };
        assert!(enabled);
        let MenuEntry::Item { enabled, .. } = find_item(&menus, "Copy Session ID") else {
            panic!("copy id");
        };
        assert!(enabled);
        let MenuEntry::Item { enabled, .. } = find_item(&menus, "Regenerate Title") else {
            panic!("regenerate");
        };
        assert!(!enabled);
        let MenuEntry::Item { enabled, .. } = find_item(&menus, "Collapse All Workspaces") else {
            panic!("collapse");
        };
        assert!(enabled);
    }

    #[test]
    fn reveal_label_and_sidebar_shortcuts_follow_platform() {
        let mut state = state();
        let menus = model(&state, true);
        find_item(&menus, "Reveal in Finder");
        let MenuEntry::Item {
            command,
            shortcut,
            enabled,
            ..
        } = find_item(&menus, "Search Workspaces & Sessions…")
        else {
            panic!("search item");
        };
        assert_eq!(*command, Some(MenuCommand::SearchDirectory));
        assert_eq!(*shortcut, Some("mod+k"));
        assert!(*enabled);
        let MenuEntry::Item {
            command, shortcut, ..
        } = find_item(&menus, "Expand All Workspaces")
        else {
            panic!("collapse item");
        };
        assert_eq!(*command, Some(MenuCommand::ToggleCollapseAll));
        assert_eq!(*shortcut, Some("mod+shift+e"));

        state.os = Some(Os::Windows);
        find_item(&model(&state, true), "Reveal in Explorer");
        state.os = Some(Os::Linux);
        state.chinese = true;
        find_item(&model(&state, true), "在文件管理器中显示");
    }

    #[test]
    fn all_shortcuts_are_valid() {
        for macos in [true, false] {
            for entry in entries(&model(&state(), macos)) {
                if let MenuEntry::Item {
                    shortcut: Some(shortcut),
                    ..
                } = entry
                {
                    Shortcut::parse(shortcut, true)
                        .unwrap_or_else(|error| panic!("{shortcut}: {}", error.0));
                    Shortcut::parse(shortcut, false)
                        .unwrap_or_else(|error| panic!("{shortcut}: {}", error.0));
                }
            }
        }
    }
}
