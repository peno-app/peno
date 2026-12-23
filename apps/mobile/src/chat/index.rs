use super::controls::{picker_item, picker_popup_style, picker_trigger};
use super::*;

fn session_row(
    row: ReadSignal<Session>,
    agent_icons: Memo<BTreeMap<String, ImageSrc>>,
    clock: Signal<u64>,
    open: impl Fn() + 'static,
) -> impl IntoElement {
    let id = row.get_untracked().id;
    let status = move || row.with(|s| s.status);
    let age =
        computed(move || crate::i18n::session_age(row.with(|s| s.updated_at_ms), clock.get()));
    button()
        .test_id(&format!("chat-open-{id}"))
        .accessibility_label(move || {
            row.with(|s| {
                let mut parts = vec![
                    s.title.clone(),
                    s.agent.clone(),
                    status_label(s.status).into(),
                ];
                if s.pinned {
                    parts.push(tr("Pinned", "已置顶").into());
                }
                if !age.with(String::is_empty) {
                    parts.push(age.get());
                }
                Some(SharedString::from(parts.join(", ")))
            })
        })
        .w_full()
        .min_h_12()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_3()
        .rounded_2xl()
        .transition_colors()
        .duration(100.)
        .ease_out()
        .hover(|s| s.bg(BLUE.opacity(0.05)))
        .active(|s| s.bg(BLUE.opacity(0.12)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(open)
        .child(
            view()
                .w_3()
                .h_3()
                .flex_shrink_0()
                .rounded_full()
                .border_2()
                .border_color(move || tint(status()))
                .bg(move || {
                    if status() == Status::Idle {
                        MUTED.opacity(0.)
                    } else {
                        tint(status())
                    }
                }),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.))
                .gap_1()
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_baseline()
                        .gap_2()
                        .child(
                            text(move || row.with(|s| s.title.clone()))
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(INK),
                        )
                        .child(
                            text(move || age.get())
                                .flex_shrink_0()
                                .tabular_nums()
                                .text_size(px(13.))
                                .text_color(MUTED),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(crate::ui::session_agent(
                            move || row.with(|s| s.agent.clone()),
                            move || {
                                row.with(|s| {
                                    let id = s.agent_id.as_ref()?;
                                    agent_icons.with(|icons| icons.get(id).cloned())
                                })
                            },
                        ))
                        .child(
                            text(move || format!("· {}", status_label(status())))
                                .text_size(px(13.))
                                .text_color(move || tint(status())),
                        )
                        .child(when(
                            move || row.with(|s| s.pinned),
                            || {
                                text(|| tr("Pinned", "已置顶"))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(BLUE)
                            },
                        )),
                ),
        )
}

impl Chat {
    pub(super) fn index(self) -> impl IntoElement {
        let now_ms = || chrono::Utc::now().timestamp_millis() as u64;
        let clock = signal(now_ms());
        set_interval(Duration::from_secs(60), move || clock.set(now_ms()));
        // Decode once per provider when the desktop changes the catalog, not per row.
        let agent_icons = computed(move || {
            self.agent_icons.with(|icons| {
                icons
                    .iter()
                    .filter(|(_, svg)| nsh_core::svg::size(svg.as_bytes()).is_ok())
                    .map(|(id, svg)| (id.clone(), ImageSrc::svg_markup(svg)))
                    .collect::<BTreeMap<_, _>>()
            })
        });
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
                scroll()
                    .flex_1()
                    .w_full()
                    .keyboard_taps(KeyboardTaps::Handled)
                    .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
                    .child(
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
                                                    tr(
                                                        "Try a different search.",
                                                        "换个关键词试试。",
                                                    )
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
                                move |row, index| {
                                    let id = row.get_untracked().id;
                                    view()
                                        .w_full()
                                        .child(when(
                                            move || index.get() != 0,
                                            || {
                                                view()
                                                    .ml_9()
                                                    .mr_3()
                                                    .h(px(1.))
                                                    .bg(MUTED.opacity(0.12))
                                            },
                                        ))
                                        .child(session_row(row, agent_icons, clock, move || {
                                            self.request(Command::Open { session: id })
                                        }))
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

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{ColorScheme, EngineConfig};
    use nsh_testing::Headless;

    #[component]
    fn Fixture() -> impl IntoElement {
        let chat = Chat::new(signal(String::new()), signal(vec![Route::Home]));
        let snapshot = |id: &str| View::Sessions {
            workspace: "Demo".into(),
            workspace_count: 1,
            agent: None,
            agents: vec![],
            agent_icons: BTreeMap::from([
                ("future".into(), ICON_SEARCH.into()),
                ("invalid".into(), "not an SVG".into()),
            ]),
            sessions: vec![Session {
                id: 7,
                title: "Review".into(),
                agent: "Future Agent".into(),
                agent_id: Some(id.into()),
                status: Status::Idle,
                writable: false,
                pinned: true,
                updated_at_ms: None,
            }],
            truncated: false,
            capabilities: Capabilities::default(),
        };
        chat.apply(snapshot("future"), false);
        view()
            .flex_1()
            .child(chat.index())
            .child(button().child(text("Replace")).on_press(move || {
                chat.apply(snapshot("invalid"), false);
            }))
    }

    #[test]
    fn session_agent_uses_the_desktop_icon_without_a_local_provider() -> Result<(), String> {
        for scheme in [ColorScheme::Light, ColorScheme::Dark] {
            let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
            config.environment.color_scheme = scheme;
            config.environment.reduce_motion = true;
            config.viewport = Size::new(px(350.), px(844.));
            let mut app = Headless::start(config).unwrap();
            let icon = "id:chat-open-7 >> id:chat-agent-icon";
            let name = "id:chat-open-7 >> text:Future Agent";
            app.wait_for(icon)?;
            let bounds = app.screen().layout(icon)?.unwrap().bounds;
            let label = app.screen().layout(name)?.unwrap().bounds;
            assert_eq!(label.origin.x - bounds.right(), px(4.));
            assert_eq!(bounds.size, Size::new(px(24.), px(24.)));
            let tile = app.screen().view_style(icon)?.unwrap();
            let muted = nsh_base::Theme::default().muted.opacity(0.8);
            let background = if scheme == ColorScheme::Dark {
                muted.dark
            } else {
                muted.light
            };
            assert_eq!(
                tile.background_color,
                Some(nsh_core::Color::from(background).0)
            );
            assert_eq!(tile.corner_radii, [px(24. * 0.28); 4]);
            let row = app.screen().accessibility(Some("id:chat-open-7"))?.unwrap();
            assert_eq!(row.name.matches("Future Agent").count(), 1);
            app.type_text("id:chat-search", "future")?;
            app.wait_for(icon)?;
            app.press("Replace")?;
            app.wait_for_gone(icon, Duration::from_secs(2))?;
            app.wait_for(name)?;
            assert_eq!(
                app.screen().layout(name)?.unwrap().bounds.origin.x,
                bounds.origin.x
            );
        }
        Ok(())
    }
}
