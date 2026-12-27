//! Local filters for the Schedule and Usage panes. Never change the daemon's provider selection.

use std::hash::Hash;

use nsh_base::theme;
use nsh_core::element::LinkedSignal;
use nsh_core::prelude::*;

use super::{
    Directory, icon_sized, icons, section_header, sidebar_search_empty,
    sidebar_workspace_drop_preview_layer,
};
use crate::agent::provider::ProviderKind;
use crate::i18n::{search_result_count, tr};
use crate::state::{AutomationId, Store};
use crate::ui::controls::{ControlSize, RowButton, RowTone, USAGE_ICON, provider_icon_view};

pub(super) fn automations(
    store: Store,
    query: Signal<String>,
    selected: LinkedSignal<Option<AutomationId>>,
) -> impl IntoElement {
    let tasks = computed(move || {
        store.automations_signal().with(|rows| {
            rows.iter()
                .map(|a| (a.id, a.name.clone()))
                .collect::<Vec<_>>()
        })
    });
    directory_list(
        store,
        Directory::Schedule,
        query,
        tasks,
        row(
            "sidebar-automation-all",
            || tr("All automations", "全部任务"),
            icon_sized(icons::CLOCK_ICON, 16.0),
            selected,
            None,
        ),
        move |id, name| {
            row(
                format!("sidebar-automation-{id}"),
                move || name.clone(),
                icon_sized(icons::CLOCK_ICON, 16.0),
                selected,
                Some(id),
            )
        },
    )
}

pub(super) fn usage(
    store: Store,
    query: Signal<String>,
    selected: LinkedSignal<Option<ProviderKind>>,
) -> impl IntoElement {
    let providers = computed(move || {
        store.quotas_signal().with(|rows| {
            rows.iter()
                .map(|q| (q.provider, q.provider.display_name().to_owned()))
                .collect::<Vec<_>>()
        })
    });
    directory_list(
        store,
        Directory::Usage,
        query,
        providers,
        row(
            "sidebar-usage-all",
            || tr("All providers", "全部智能体"),
            icon_sized(USAGE_ICON, 16.0),
            selected,
            None,
        ),
        move |provider, name| {
            row(
                format!("sidebar-usage-{}", provider.as_str()),
                move || name.clone(),
                provider_icon_view(provider, 16.0),
                selected,
                Some(provider),
            )
        },
    )
}

fn row<K: Copy + Eq + 'static>(
    id: impl Into<String>,
    name: impl Fn() -> String + Clone + 'static,
    icon: impl IntoElement,
    selected: LinkedSignal<Option<K>>,
    key: Option<K>,
) -> impl IntoElement {
    view().w_full().px_4().py_1().child(
        RowButton::new(name.clone())
            .test_id(id)
            .tone(RowTone::Sidebar)
            .size(ControlSize::Lg)
            .selected(move || selected.get() == key)
            .on_press(move || selected.set(key))
            .child(
                view()
                    .text_color(move || theme().muted_foreground)
                    .child(icon),
            )
            .child(
                text(name)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(move || theme().sidebar_foreground),
            )
            .into_element(),
    )
}

fn directory_list<K: Copy + Eq + Hash + 'static, E: IntoElement>(
    store: Store,
    directory: Directory,
    query: Signal<String>,
    rows: Memo<Vec<(K, String)>>,
    all: impl IntoElement,
    render: impl Fn(K, String) -> E + Copy + 'static,
) -> impl IntoElement {
    let search = computed(move || query.with(|q| q.trim().to_lowercase()));
    let searching = move || !search.with(String::is_empty);
    let matches = computed(move || {
        let q = search.get();
        rows.with(|rows| {
            rows.iter()
                .filter(|(_, name)| q.is_empty() || name.to_lowercase().contains(&q))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    view()
        .flex_1()
        .w_full()
        .relative()
        .child(
            view()
                .style_when(move || rows.with(Vec::is_empty), |s| s.hidden())
                .child(all),
        )
        .child(when(
            move || searching() && !matches.with(Vec::is_empty),
            move || section_header(move || search_result_count(matches.with(Vec::len)), view()),
        ))
        .child(
            list(
                move || matches.with(Vec::len),
                move |at| {
                    let item = computed(move || matches.with(|rows| rows.get(at.index()).cloned()));
                    dynamic(move || item.get().map(|(key, name)| render(key, name)))
                },
            )
            .keys(move || matches.with(|rows| rows.iter().map(|(key, _)| *key).collect::<Vec<_>>()))
            .estimated_item_size(px(44.0))
            .flex_1()
            .w_full()
            .empty(
                when(searching, move || sidebar_search_empty(query, directory)).otherwise(
                    move || {
                        text(move || {
                            if directory == Directory::Schedule {
                                tr("No automations yet", "还没有定时任务")
                            } else if store.quota_refreshing_signal().get() {
                                crate::i18n::loading_usage()
                            } else {
                                tr("No usage data", "暂无用量数据")
                            }
                        })
                        .px_5()
                        .pt_3()
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                    },
                ),
            ),
        )
        .child(sidebar_workspace_drop_preview_layer(store))
}
