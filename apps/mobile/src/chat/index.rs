use super::controls::{picker_item, picker_popup_style, picker_trigger};
use super::*;

impl Chat {
    pub(super) fn index(self) -> impl IntoElement {
        let filtered = computed(move || {
            let query = self.query.with(|query| query.trim().to_lowercase());
            self.sessions.with(|rows| {
                rows.iter()
                    .filter(|session| {
                        query.is_empty()
                            || session.title.to_lowercase().contains(&query)
                            || session.agent.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .collect::<Vec<Session>>()
            })
        });
        let selected_name = move || {
            if let Some(id) = self.new_agent.get() {
                self.agents
                    .with(|agents| {
                        agents
                            .iter()
                            .find(|agent| agent.id == id)
                            .map(|agent| agent.name.clone())
                    })
                    .unwrap_or_default()
            } else {
                self.agent.get().unwrap_or_default()
            }
        };
        view()
            .w_full()
            .flex_1()
            .px(px(16.))
            .pt(px(10.))
            .gap(px(12.))
            .child(self.devices_button())
            .child(
                view()
                    .w_full()
                    .h(px(44.))
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .rounded(px(16.))
                    .bg(PANEL)
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .child(icon(ICON_SEARCH, 18.0, MUTED))
                    .child(
                        input()
                            .test_id("chat-search")
                            .label(move || tr("Search sessions", "搜索会话"))
                            .placeholder(move || tr("Search sessions…", "搜索会话…"))
                            .value(move || self.query.get())
                            .on_change(move |value: &str| self.query.set(value.into()))
                            .flex_1()
                            .min_w(px(0.))
                            .h(px(42.))
                            .text_size(px(15.))
                            .text_color(INK),
                    ),
            )
            .child(when(
                move || self.truncated.get(),
                move || {
                    view().px(px(4.)).child(
                        text(|| tr("Recent sessions only", "仅显示最近会话"))
                            .text_size(px(12.))
                            .text_color(MUTED),
                    )
                },
            ))
            .child(
                scroll().flex_1().w_full().child(
                    view()
                        .w_full()
                        .rounded(px(22.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.12))
                        .p(px(6.))
                        .gap(px(2.))
                        .child(when(
                            move || filtered.with(Vec::is_empty),
                            move || {
                                view()
                                    .w_full()
                                    .items_center()
                                    .px(px(16.))
                                    .py(px(28.))
                                    .gap(px(6.))
                                    .child(
                                        text(move || {
                                            if self.sessions.with(Vec::is_empty) {
                                                tr("No sessions yet", "还没有会话")
                                            } else {
                                                tr("No matching sessions", "没有匹配的会话")
                                            }
                                        })
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(16.))
                                        .text_color(INK),
                                    )
                                    .child(
                                        text(move || {
                                            if self.sessions.with(Vec::is_empty) {
                                                tr(
                                                    "Start a new session below.",
                                                    "点击下方按钮开始新会话。",
                                                )
                                            } else {
                                                tr("Try a different search.", "换个关键词试试。")
                                            }
                                        })
                                        .text_size(px(13.))
                                        .text_color(MUTED),
                                    )
                            },
                        ))
                        .child(each(
                            filtered,
                            |s: &Session| s.id,
                            move |row, _| {
                                let id = row.get_untracked().id;
                                button()
                                    .test_id(&format!("chat-open-{id}"))
                                    .w_full()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.))
                                    .px(px(12.))
                                    .py(px(10.))
                                    .rounded(px(16.))
                                    .active(|s| s.bg(BLUE.opacity(0.06)))
                                    .on_press(move || self.request(Command::Open { session: id }))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .gap(px(4.))
                                            .child(
                                                text(move || row.get().title)
                                                    .truncate()
                                                    .text_size(px(16.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(INK),
                                            )
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .child(
                                                        view()
                                                            .w(px(7.))
                                                            .h(px(7.))
                                                            .rounded_full()
                                                            .bg(move || tint(row.get().status)),
                                                    )
                                                    .child(
                                                        text(move || row.get().agent)
                                                            .text_size(px(12.))
                                                            .text_color(MUTED),
                                                    )
                                                    .child(
                                                        text(move || {
                                                            status_label(row.get().status)
                                                        })
                                                        .text_size(px(12.))
                                                        .text_color(move || tint(row.get().status)),
                                                    )
                                                    .child(when(
                                                        move || row.get().pinned,
                                                        || {
                                                            view()
                                                                .px(px(6.))
                                                                .py(px(1.))
                                                                .rounded(px(6.))
                                                                .bg(BLUE.opacity(0.10))
                                                                .child(
                                                                    text(|| tr("Pinned", "已置顶"))
                                                                        .text_size(px(10.))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(BLUE),
                                                                )
                                                        },
                                                    )),
                                            ),
                                    )
                                    .child(icon(ICON_CHEVRON_RIGHT, 16.0, MUTED))
                            },
                        )),
                ),
            )
            .child(self.error_view())
            .child(
                when(
                    move || !self.agents.with(Vec::is_empty),
                    move || {
                        view()
                            .w_full()
                            .rounded(px(22.))
                            .bg(PANEL)
                            .border_1()
                            .border_color(MUTED.opacity(0.12))
                            .p(px(12.))
                            .gap(px(10.))
                            .child(
                                view()
                                    .gap(px(6.))
                                    .child(label(|| tr("New session agent", "新建会话智能体")))
                                    .child(
                                        select()
                                            .items(move || {
                                                self.agents.with(|agents| {
                                                    agents
                                                        .iter()
                                                        .map(|agent| {
                                                            SelectItem::new(
                                                                agent.id.clone(),
                                                                agent.name.clone(),
                                                            )
                                                        })
                                                        .collect::<Vec<_>>()
                                                })
                                            })
                                            .value(move || {
                                                self.new_agent
                                                    .get()
                                                    .or_else(|| {
                                                        let default = self.agent.get()?;
                                                        self.agents.with(|agents| {
                                                            agents
                                                                .iter()
                                                                .find(|agent| {
                                                                    agent.name == default
                                                                        || agent.id == default
                                                                })
                                                                .map(|agent| agent.id.clone())
                                                        })
                                                    })
                                                    .map(SharedString::from)
                                            })
                                            .on_change(move |value: &Option<SharedString>| {
                                                if let Some(id) = value {
                                                    self.new_agent.set(Some(id.to_string()));
                                                }
                                            })
                                            .disabled(move || self.pending.get())
                                            .accessibility_label(tr(
                                                "New session agent",
                                                "新建会话智能体",
                                            ))
                                            .item_class("rounded-[10px] focus:bg-accent")
                                            .popup_style(picker_popup_style)
                                            .render_item(|entry: &SelectEntry| {
                                                picker_item(
                                                    format!("chat-agent-{}", entry.value),
                                                    entry.title.to_string(),
                                                )
                                            })
                                            .trigger(picker_trigger(
                                                "chat-agent-trigger",
                                                move || selected_name(),
                                            )),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("chat-new")
                                    .h(px(48.))
                                    .w_full()
                                    .rounded(px(16.))
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(8.))
                                    .bg(BLUE_BUTTON)
                                    .active(|s| s.opacity(0.78))
                                    .on_press(move || self.create_session())
                                    .child(icon(ICON_PLUS, 18.0, WHITE))
                                    .child(
                                        text(move || {
                                            format!(
                                                "{}  ·  {}",
                                                tr("New session", "新建会话"),
                                                selected_name()
                                            )
                                        })
                                        .text_size(px(16.))
                                        .text_color(WHITE)
                                        .font_weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                    },
                )
                .otherwise(move || {
                    view()
                        .w_full()
                        .rounded(px(22.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.12))
                        .px(px(16.))
                        .py(px(14.))
                        .child(label(|| request_error(Problem::NoAgent)))
                }),
            )
    }
}
