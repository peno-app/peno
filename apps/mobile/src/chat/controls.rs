//! Session-scoped settings and commands. Only expose choices advertised by the desktop.
use super::*;
use crate::ui::{ICON_CHECK, ICON_SHIELD_CHECK, feedback_ms, icon_control, row_control};

const MODEL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5"/></svg>"#;
const EFFORT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12h5l3-9 4 18 3-9h5"/></svg>"#;
pub(super) const PIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3h12M8 3v7l-4 5h16l-4-5V3M12 15v7"/></svg>"#;
const ARCHIVE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3h18v5H3zM5 8v13h14V8M10 12h4"/></svg>"#;
const TRASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7"/></svg>"#;

pub(super) fn sheet_body() -> nsh_core::element::View {
    view()
        .w_full()
        .rounded_t(px(26.))
        .bg(PAPER)
        .pl_safe_area_plus(px(16.))
        .pr_safe_area_plus(px(16.))
        .pb_safe_area_plus(px(12.))
        .child(grabber())
}

fn grabber() -> impl IntoElement {
    view()
        .w_full()
        .items_center()
        .py(px(10.))
        .accessibility_elements_hidden(true)
        .child(view().w_10().h(px(5.)).rounded_full().bg(OUTLINE))
}

pub(super) fn sheet_heading(
    title: &'static str,
    close_id: &str,
    open: Signal<bool>,
    done: bool,
) -> impl IntoElement + use<> {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .pl(px(6.))
        .gap_2()
        .pb_3()
        .child(
            text(title)
                .flex_1()
                .min_w_0()
                .role(AccessibilityRole::Header)
                .text_size(px(19.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK),
        )
        .child(if done {
            row_control(close_id)
                .min_w_12()
                .px_2()
                .justify_center()
                .rounded_xl()
                .on_press(move || open.set(false))
                .child(
                    text(|| tr("Done", "完成"))
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(BLUE),
                )
        } else {
            icon_control(close_id)
                .accessibility_label(tr("Close", "关闭"))
                .on_press(move || open.set(false))
                .child(
                    view()
                        .size(px(34.))
                        .rounded_full()
                        .bg(QUIET)
                        .items_center()
                        .justify_center()
                        .child(icon(ICON_CLOSE, 17., MUTED)),
                )
        })
}

/// A native sheet menu owns focus, dismissals, keyboard navigation and scrolling.
fn sheet_menu(
    id: &str,
    title: &'static str,
    open: Signal<bool>,
    trigger: impl IntoElement,
    items: impl IntoElement,
    on_open: impl Fn() + 'static,
) -> nsh_base::MenuElement {
    menu()
        .test_id(id)
        .open(move || Some(open.get()))
        .on_open_change(move |event: &nsh_base::MenuEvent| {
            if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    on_open();
                }
            }
        })
        .presentation(MenuPresentation::Sheet)
        .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
        .popup_style(|s| {
            s.rounded_t(px(26.))
                .bg(PAPER)
                .pb_safe_area_plus(px(12.))
                .pl_safe_area_plus(px(16.))
                .pr_safe_area_plus(px(16.))
        })
        .grabber(true)
        .grabber_style(|s| s.w_full().items_center())
        .grabber_content(grabber())
        .trigger(trigger)
        .child(
            view()
                .w_full()
                .child(sheet_heading(title, &format!("{id}-close"), open, false))
                .child(items),
        )
}

fn choice_item(
    test_id: String,
    selected: impl Fn() -> bool + Copy + 'static,
    title: impl Fn() -> String + Copy + 'static,
    description: Option<String>,
    on_choose: impl Fn() + 'static,
) -> impl IntoElement {
    menu_item()
        .test_id(&test_id)
        .role(AccessibilityRole::MenuItemRadio)
        .checked(selected)
        .accessibility_label(move || Some(SharedString::from(title())))
        .on_select(on_choose)
        .w_full()
        .min_h(px(66.))
        .mb(px(9.))
        .px(px(18.))
        .py_2()
        .rounded(px(14.))
        .flex_row()
        .items_center()
        .gap_3()
        .transition_colors()
        .duration(feedback_ms)
        .ease_out()
        .hover(|s| s.bg(QUIET))
        .active(|s| s.bg(OUTLINE))
        .checked_style(|s| s.bg(ACCENT_TINT))
        .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    text(title)
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(
                    description
                        .filter(|s| !s.is_empty())
                        .map(|s| text(s).text_sm().text_color(MUTED)),
                ),
        )
        .child(when(selected, || icon(ICON_CHECK, 20., BLUE)))
}

impl Chat {
    pub(super) fn has_controls(self) -> bool {
        self.capabilities.with(|c| c.controls)
            && self.controls.with(|c| {
                !c.models.is_empty()
                    || c.allow_default_effort
                    || !c.effort_options.is_empty()
                    || !c.permission_modes.is_empty()
            })
    }

    fn picker(
        self,
        key: &'static str,
        title: &'static str,
        glyph: &'static str,
        value: impl Fn() -> String + Copy + 'static,
        items: impl IntoElement,
        on_open: impl Fn() + 'static,
    ) -> impl IntoElement {
        let open = signal(false);
        let trigger = row_control(&format!("chat-{key}-trigger"))
            .accessibility_label(title)
            .accessibility_hint(move || Some(SharedString::from(value())))
            .w_full()
            .min_h(px(70.))
            .px_4()
            .py_2()
            .gap_3()
            .rounded_xl()
            .selected(open)
            .selected_style(|s| s.bg(QUIET))
            .disabled(move || self.pending.get())
            .child(icon(glyph, 21., INK))
            .child(dynamic(move || {
                let inline = font_scale() <= 1.15 && window().width >= px(360.);
                view()
                    .flex_1()
                    .min_w_0()
                    .ml(px(10.))
                    .gap_2()
                    .when(inline, |s| s.flex_row().items_center())
                    .child(
                        text(title)
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(INK),
                    )
                    .child(
                        text(value)
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .text_color(MUTED)
                            .when(inline, |s| s.flex_1().text_right()),
                    )
            }))
            .child(icon(ICON_CHEVRON_RIGHT, 17., MUTED));
        view()
            .w_full()
            .child(sheet_menu(
                &format!("chat-{key}-menu"),
                title,
                open,
                trigger,
                items,
                on_open,
            ))
            .child(view().ml(px(60.)).mr_2().h(px(1.)).bg(BORDER))
    }

    fn controls_panel(self) -> impl IntoElement {
        view()
            .w_full()
            .child(when(
                move || self.controls.with(|c| !c.models.is_empty()),
                move || {
                    self.picker(
                        "model",
                        tr("Model", "模型"),
                        MODEL,
                        move || {
                            self.controls.with(|c| {
                                c.model
                                    .as_ref()
                                    .map(|m| m.name.clone())
                                    .unwrap_or_else(|| tr("Default", "默认").to_owned())
                            })
                        },
                        view()
                            .w_full()
                            .child(each(
                                move || self.controls.with(|c| c.models.clone()),
                                |model: &ModelOption| (model.provider.clone(), model.id.clone()),
                                move |model, _| {
                                    let initial = model.get_untracked();
                                    choice_item(
                                        format!("chat-model-{}", initial.id),
                                        move || {
                                            model.with(|m| {
                                                self.controls.with(|c| {
                                                    c.model.as_ref().is_some_and(|chosen| {
                                                        chosen.id == m.id
                                                            && chosen.provider == m.provider
                                                    })
                                                })
                                            })
                                        },
                                        move || model.get().name,
                                        if initial.id == "default" {
                                            Some(
                                                tr("Use the agent’s default", "使用智能体默认模型")
                                                    .into(),
                                            )
                                        } else {
                                            initial.provider
                                        },
                                        move || self.set_model(model.get_untracked()),
                                    )
                                },
                            ))
                            .child(
                                menu_item()
                                    .test_id("chat-model-refresh")
                                    .on_select(move || {
                                        if let Some(session) = self.current.get_untracked() {
                                            self.request(Command::RefreshModels {
                                                session: session.id,
                                                force: true,
                                            });
                                        }
                                    })
                                    .w_full()
                                    .min_h(px(56.))
                                    .mb(px(9.))
                                    .px_4()
                                    .py_2()
                                    .rounded(px(14.))
                                    .flex_row()
                                    .items_center()
                                    .hover(|s| s.bg(QUIET))
                                    .active(|s| s.bg(OUTLINE))
                                    .child(
                                        text(|| tr("Refresh models", "刷新模型"))
                                            .text_base()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(INK),
                                    ),
                            ),
                        move || {
                            if let Some(session) = self.current.get_untracked() {
                                self.request(Command::RefreshModels {
                                    session: session.id,
                                    force: false,
                                });
                            }
                        },
                    )
                },
            ))
            .child(when(
                move || {
                    self.controls
                        .with(|c| c.allow_default_effort || !c.effort_options.is_empty())
                },
                move || {
                    self.picker(
                        "effort",
                        tr("Reasoning effort", "思考强度"),
                        EFFORT,
                        move || {
                            self.controls.with(|c| match &c.effort {
                                Some(id) => c
                                    .effort_options
                                    .iter()
                                    .find(|option| option.id == *id)
                                    .map(|option| effort_display_name(&option.id, &option.name))
                                    .unwrap_or_else(|| effort_display_name(id, id)),
                                None => tr("Default", "默认").to_owned(),
                            })
                        },
                        view()
                            .w_full()
                            .child(when(
                                move || self.controls.with(|c| c.allow_default_effort),
                                move || {
                                    choice_item(
                                        "chat-effort-default".into(),
                                        move || self.controls.with(|c| c.effort.is_none()),
                                        || tr("Default", "默认").to_owned(),
                                        Some(
                                            tr("Use the model’s default", "使用模型默认的思考深度")
                                                .into(),
                                        ),
                                        move || self.set_effort(None),
                                    )
                                },
                            ))
                            .child(each(
                                move || self.controls.with(|c| c.effort_options.clone()),
                                |opt: &probe::app::EffortOption| opt.id.clone(),
                                move |option, _| {
                                    let id = option.get_untracked().id;
                                    choice_item(
                                        format!("chat-effort-{id}"),
                                        move || {
                                            option.with(|o| {
                                                self.controls
                                                    .with(|c| c.effort.as_ref() == Some(&o.id))
                                            })
                                        },
                                        move || {
                                            option.with(|o| effort_display_name(&o.id, &o.name))
                                        },
                                        effort_hint_for(&id).map(str::to_owned),
                                        move || self.set_effort(Some(option.get_untracked().id)),
                                    )
                                },
                            )),
                        || {},
                    )
                },
            ))
            .child(when(
                move || self.controls.with(|c| !c.permission_modes.is_empty()),
                move || {
                    self.picker(
                        "permission",
                        tr("Permissions", "权限模式"),
                        ICON_SHIELD_CHECK,
                        move || self.controls.with(|c| permission_label(&c.permission_mode)),
                        each(
                            move || self.controls.with(|c| c.permission_modes.clone()),
                            |mode| mode.clone(),
                            move |mode, _| {
                                let id = mode.get_untracked();
                                choice_item(
                                    format!("chat-permission-{id}"),
                                    move || self.controls.with(|c| c.permission_mode == mode.get()),
                                    move || permission_label(&mode.get()),
                                    permission_description(&id).map(str::to_owned),
                                    move || self.set_permission_mode(mode.get_untracked()),
                                )
                            },
                        ),
                        || {},
                    )
                },
            ))
    }

    pub(super) fn session_sheet(self) -> impl IntoElement {
        let context = move || {
            let agent = self
                .current
                .with(|s| s.as_ref().map(|s| s.agent.clone()).unwrap_or_default());
            [agent, self.workspace.get()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  ")
        };
        sheet_body().test_id("chat-session-sheet")
            .child(sheet_heading(tr("Session controls", "会话控制"), "chat-sheet-done", self.sheet_open, true))
            .child(when(move || self.has_controls(), move || {
                scroll().w_full().max_h(move || window().height * 0.72).child(view().w_full()
                    .child(when(move || !context().is_empty(), move || text(context).px_2().pb_4().text_size(px(15.)).text_color(MUTED)))
                    .child(self.controls_panel())
                    .child(text(|| tr("Changes apply only to this session. Your draft stays in place.", "设置仅对本次会话生效，草稿会保留。"))
                        .px_2().pt_5().text_sm().line_height(px(19.)).text_color(MUTED)))
            }))
    }

    pub(super) fn more_menu(self) -> impl IntoElement {
        let open = signal(false);
        let trigger = ui::header_icon_control("chat-more")
            .selected(open)
            .accessibility_label(tr("More", "更多"))
            .child(icon(ICON_MORE, 21., INK));
        sheet_menu(
            "chat-actions-menu",
            tr("Session actions", "会话操作"),
            open,
            trigger,
            view()
                .w_full()
                .child(self.menu_action(
                    "chat-rename",
                    crate::ui::process::PEN,
                    i18n::rename,
                    false,
                    move || self.rename(),
                ))
                .child(self.menu_action(
                    "chat-pin",
                    PIN,
                    move || {
                        if self.current.with(|s| s.as_ref().is_some_and(|s| s.pinned)) {
                            tr("Unpin session", "取消置顶")
                        } else {
                            tr("Pin session", "置顶会话")
                        }
                    },
                    false,
                    move || self.pin_session(),
                ))
                .child(
                    self.menu_action("chat-archive", ARCHIVE, i18n::archive, false, move || {
                        self.archive_session()
                    }),
                )
                .child(menu_separator().h(px(1.)).mx_4().bg(BORDER))
                .child(
                    self.menu_action("chat-delete", TRASH, i18n::delete, true, move || {
                        self.delete_session()
                    }),
                ),
            || {},
        )
    }

    fn menu_action(
        self,
        id: &'static str,
        glyph: &'static str,
        label: impl Fn() -> &'static str + 'static,
        destructive: bool,
        press: impl Fn() + 'static,
    ) -> impl IntoElement {
        let ink = if destructive { RED } else { INK };
        menu_item()
            .test_id(id)
            .disabled(move || self.pending.get())
            .destructive(destructive)
            .on_select(press)
            .w_full()
            .min_h(px(64.))
            .flex_row()
            .items_center()
            .gap(px(22.))
            .px_4()
            .rounded_xl()
            .transition_colors()
            .duration(feedback_ms)
            .ease_out()
            .hover(|s| s.bg(QUIET))
            .active(|s| s.bg(OUTLINE))
            .focus_visible(|s| s.outline(px(2.)).outline_color(FOCUS))
            .child(icon(glyph, 21., ink))
            .child(
                text(label)
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink),
            )
    }
}

fn effort_display_name(id: &str, fallback: &str) -> String {
    peno_chat_presentation::effort_label(id, Some(fallback), i18n::chinese())
}

fn effort_hint_for(id: &str) -> Option<&'static str> {
    Some(match id {
        "off" | "none" | "disabled" => tr(
            "Fastest response without extra reasoning",
            "不开启额外推理，响应最快",
        ),
        "minimal" => tr("Light reasoning for simple tasks", "轻度推理，适合简单任务"),
        "low" => tr("Simple, quick requests", "轻度思考，兼顾响应速度"),
        "medium" => tr("Balance depth and latency", "均衡思考深度与响应速度"),
        "high" => tr(
            "Spend more time on complex tasks",
            "更深入推理，适合复杂任务",
        ),
        "xhigh" | "max" | "ultra" => tr(
            "Maximum reasoning depth, slower responses",
            "最深思考强度，响应时间更长",
        ),
        _ => return None,
    })
}

fn permission_label(mode: &str) -> String {
    peno_chat_presentation::permission_mode_label(mode, i18n::chinese())
}

fn permission_description(mode: &str) -> Option<&'static str> {
    Some(match mode {
        "ask" => tr("Review each tool request.", "操作按需由你审批"),
        "accept-edits" => tr(
            "Allow edits, ask about commands.",
            "文件编辑直接允许，其他操作按需审批",
        ),
        "auto" => tr(
            "Let the agent assess each action.",
            "由智能体自动审批操作，必要时由你确认",
        ),
        "full-access" => tr(
            "Run all tools without asking.",
            "直接允许工作区外文件访问和联网命令",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{ColorScheme, EngineConfig};
    use nsh_testing::Headless;

    #[test]
    fn permission_and_effort_labels_match_desktop_labels() {
        for (mode, en, zh) in [
            ("ask", "Default permissions", "默认权限"),
            ("accept-edits", "Auto accept edits", "允许编辑"),
            ("auto", "Auto-review", "自动审批"),
            ("full-access", "Full access", "完全访问"),
        ] {
            assert_eq!(
                peno_chat_presentation::permission_mode_label(mode, false),
                en
            );
            assert_eq!(
                peno_chat_presentation::permission_mode_label(mode, true),
                zh
            );
        }
        assert_eq!(
            peno_chat_presentation::permission_mode_label("custom-mode", false),
            "custom-mode"
        );
        assert_eq!(
            peno_chat_presentation::effort_label("persistent", None, false),
            "Persistent"
        );
        assert_eq!(
            peno_chat_presentation::effort_label("xhigh", Some("Ignored"), false),
            "Extra high"
        );
        assert_eq!(
            peno_chat_presentation::effort_label("custom", Some("Custom label"), false),
            "Custom label"
        );
    }

    #[component]
    fn ControlsFixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.workspace.set("Workbench".into());
        chat.capabilities.update(|c| c.controls = true);
        chat.current.set(Some(Session {
            id: 7,
            title: "Demo".into(),
            agent: "Claude".into(),
            agent_id: Some("claude".into()),
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        chat.controls.set(SessionControls {
            model: Some(ModelOption {
                id: "sonnet".into(),
                name: "Claude Sonnet".into(),
                provider: None,
            }),
            models: vec![
                ModelOption {
                    id: "sonnet".into(),
                    name: "Claude Sonnet".into(),
                    provider: None,
                },
                ModelOption {
                    id: "opus".into(),
                    name: "Claude Opus".into(),
                    provider: None,
                },
            ],
            effort: Some("high".into()),
            effort_options: vec![
                probe::app::EffortOption {
                    id: "low".into(),
                    name: "Low".into(),
                },
                probe::app::EffortOption {
                    id: "high".into(),
                    name: "High".into(),
                },
            ],
            allow_default_effort: true,
            permission_mode: "ask".into(),
            permission_modes: vec![
                "ask".into(),
                "accept-edits".into(),
                "auto".into(),
                "full-access".into(),
            ],
        });
        let (tx, mut rx) = mpsc::channel(1);
        chat.commands.replace(Some(tx));
        spawn(async move {
            while let Some(command) = rx.recv().await {
                chat.controls.update(|c| match command {
                    Command::SetPermissionMode { session: 7, mode } => c.permission_mode = mode,
                    Command::SetModel {
                        session: 7,
                        id,
                        provider,
                    } => {
                        c.model = c
                            .models
                            .iter()
                            .find(|m| m.id == id && m.provider == provider)
                            .cloned()
                    }
                    Command::SetEffort { session: 7, effort } => c.effort = effort,
                    Command::RefreshModels { session: 7, .. } => {}
                    _ => panic!("unexpected command"),
                });
                chat.pending.set(false);
            }
        });
        chat.sheet_open.set(true);
        view().flex_1().child(chat.conversation())
    }

    #[test]
    fn model_picker_requests_catalog_on_open_and_explicit_refresh() -> Result<(), String> {
        #[component]
        fn ModelRefreshFixture() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home]));
            chat.phase.set(Phase::Online);
            chat.capabilities.update(|c| c.controls = true);
            chat.current.set(Some(Session {
                id: 7,
                title: "Demo".into(),
                agent: "Claude".into(),
                agent_id: Some("claude".into()),
                last_message: None,
                status: Status::Idle,
                writable: true,
                pinned: false,
                draft: false,
                updated_at_ms: None,
            }));
            chat.controls.set(SessionControls {
                model: Some(ModelOption {
                    id: "sonnet".into(),
                    name: "Claude Sonnet".into(),
                    provider: None,
                }),
                models: vec![ModelOption {
                    id: "sonnet".into(),
                    name: "Claude Sonnet".into(),
                    provider: None,
                }],
                effort: None,
                effort_options: vec![],
                allow_default_effort: false,
                permission_mode: "ask".into(),
                permission_modes: vec!["ask".into()],
            });
            let (tx, mut rx) = mpsc::channel(4);
            chat.commands.replace(Some(tx));
            let sent = signal(String::new());
            spawn(async move {
                while let Some(command) = rx.recv().await {
                    if let Command::RefreshModels { session, force } = command {
                        sent.set(format!("{session}:{force}"));
                    }
                    chat.pending.set(false);
                }
            });
            chat.sheet_open.set(true);
            view()
                .flex_1()
                .child(chat.conversation())
                .child(text(move || sent.get()).test_id("sent-refresh"))
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ModelRefreshFixture>());
        config.environment.reduce_motion = true;
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-model-trigger")?;
        app.press("id:chat-model-trigger")?;
        app.wait_for("id:chat-model-refresh")?;
        app.wait_for("text:7:false")?;
        app.press("id:chat-model-refresh")?;
        app.wait_for("text:7:true")?;
        Ok(())
    }

    #[test]
    fn more_menu_keeps_the_icon_clear_and_uses_plain_action_labels() -> Result<(), String> {
        #[component]
        fn MoreMenu() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home, Route::Conversation(7)]));
            chat.phase.set(Phase::Online);
            chat.capabilities.update(|c| c.manage = true);
            nav_stack().flex_1().child(chat.conversation_page())
        }
        for (os, locale, scheme, more, labels) in [
            (
                Os::Ios,
                "zh-CN",
                ColorScheme::Light,
                "更多",
                ["重命名", "置顶会话", "归档", "删除"],
            ),
            (
                Os::Android,
                "en-US",
                ColorScheme::Dark,
                "More",
                ["Rename", "Pin session", "Archive", "Delete"],
            ),
        ] {
            let mut config = EngineConfig::new(nsh_testing::windowed_root::<MoreMenu>());
            config.environment.os = os;
            config.environment.locale = nsh_core::platform::Locale::parse(locale).unwrap();
            config.environment.locale_settings.languages =
                nsh_core::platform::Languages::one(config.environment.locale);
            config.environment.color_scheme = scheme;
            config.environment.reduce_motion = true;
            let mut app = Headless::start(config).unwrap();
            app.wait_for("id:chat-more")?;
            app.press(&format!("role:button[{more}]"))?;
            app.wait_for("id:chat-rename")?;
            let trigger = app.screen().view_style("id:chat-more")?.unwrap();
            assert_eq!(trigger.background_color, None);
            assert_eq!(app.screen().match_texts("role:menuitem")?, labels);
            app.press("id:chat-actions-menu-close")?;
            app.wait_for_gone("id:chat-rename", Duration::from_secs(2))?;
        }
        Ok(())
    }

    #[test]
    fn session_actions_confirm_the_right_command_and_keep_the_draft() -> Result<(), String> {
        use nsh_testing::DialogAnswer;
        #[component]
        fn SessionActions() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home, Route::Conversation(7)]));
            chat.phase.set(Phase::Online);
            chat.current.set(Some(Session {
                id: 7,
                title: "Search".into(),
                agent: "Fake".into(),
                agent_id: None,
                last_message: None,
                status: Status::Idle,
                writable: true,
                pinned: false,
                draft: false,
                updated_at_ms: None,
            }));
            chat.capabilities.update(|c| c.manage = true);
            chat.draft.set("Unsaved draft".into());
            let (tx, mut rx) = mpsc::channel(1);
            chat.commands.replace(Some(tx));
            let sent = signal(String::new());
            spawn(async move {
                while let Some(command) = rx.recv().await {
                    let action = match command {
                        Command::Rename { session: 7, title } => title,
                        Command::Pin { session: 7, pinned } => {
                            chat.current.update(|s| s.as_mut().unwrap().pinned = pinned);
                            format!("pin:{pinned}")
                        }
                        Command::Archive {
                            session: 7,
                            archived: true,
                        } => "archived".to_string(),
                        Command::Delete { session: 7 } => "deleted".to_string(),
                        _ => panic!("unexpected session command"),
                    };
                    sent.set(action);
                    chat.pending.set(false);
                }
            });
            view()
                .flex_1()
                .child(chat.more_menu())
                .child(chat.conversation())
                .child(text(move || sent.get()).test_id("sent"))
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<SessionActions>());
        config.environment.reduce_motion = true;
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-more")?;
        let select = |app: &mut Headless, id: &str| -> Result<(), String> {
            app.press("id:chat-more")?;
            app.wait_for(id)?;
            app.press(id)?;
            app.wait_for_gone(id, Duration::from_secs(2))
        };
        app.on_dialog(|_| DialogAnswer::TypeAndPress {
            text: "  New title  ".into(),
            button: "Rename".into(),
        });
        select(&mut app, "id:chat-rename")?;
        app.wait_for("New title")?;
        select(&mut app, "id:chat-pin")?;
        app.wait_for("text:pin:true")?;
        app.wait_for("id:chat-pinned")?;
        select(&mut app, "id:chat-pin")?;
        app.wait_for("text:pin:false")?;
        app.on_dialog(|_| DialogAnswer::Press("Cancel".into()));
        select(&mut app, "id:chat-archive")?;
        select(&mut app, "id:chat-delete")?;
        assert!(app.screen().matches("text:pin:false")?);
        app.on_dialog(|_| DialogAnswer::Press("Archive".into()));
        select(&mut app, "id:chat-archive")?;
        app.wait_for("archived")?;
        app.on_dialog(|_| DialogAnswer::Press("Delete".into()));
        select(&mut app, "id:chat-delete")?;
        app.wait_for("deleted")?;
        assert_eq!(app.screen().dialogs().len(), 5);
        assert_eq!(
            app.screen().input_text("id:chat-input")?,
            Some("Unsaved draft")
        );
        Ok(())
    }

    #[test]
    fn permission_changes_keep_the_draft_and_confirm_full_access() -> Result<(), String> {
        use nsh_testing::DialogAnswer;
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ControlsFixture>());
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).map_err(|e| e.to_string())?;
        let notice = "id:chat-permission-notice";
        app.wait_for("id:chat-sheet-done")?;
        app.press("id:chat-sheet-done")?;
        app.wait_for_gone("id:chat-session-sheet", Duration::from_secs(2))?;
        app.wait_for("id:chat-input")?;
        app.type_text("id:chat-input", "keep this draft")?;
        assert!(!app.screen().matches(notice)?);
        for (mode, warning) in [
            ("accept-edits", "Auto accept edits:"),
            ("auto", "Auto-review:"),
            ("full-access", "Full access:"),
            ("ask", ""),
        ] {
            app.press("id:chat-controls")?;
            app.wait_for("id:chat-permission-trigger")?;
            app.press("id:chat-permission-trigger")?;
            app.wait_for("id:chat-permission-full-access")?;
            if mode == "full-access" {
                app.on_dialog(|_| DialogAnswer::Press("Cancel".into()));
                app.press("id:chat-permission-full-access")?;
                app.wait_for_gone("id:chat-permission-full-access", Duration::from_secs(2))?;
                assert_eq!(app.screen().dialogs().len(), 1);
                app.press("id:chat-permission-trigger")?;
                app.wait_for("id:chat-permission-auto")?;
                assert_eq!(
                    app.screen()
                        .accessibility_state("id:chat-permission-auto")?
                        .checked,
                    Some(nsh_core::Checked::True)
                );
                app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
            }
            let option = format!("id:chat-permission-{mode}");
            app.press(&option)?;
            app.wait_for_gone(&option, Duration::from_secs(2))?;
            app.press("id:chat-sheet-done")?;
            app.wait_for_gone("id:chat-session-sheet", Duration::from_secs(2))?;
            if warning.is_empty() {
                app.wait_for_gone(notice, Duration::from_secs(2))?;
            } else {
                app.wait_for(&format!("text:/{warning}/"))?;
                assert!(app.screen().matches(notice)?);
            }
            assert_eq!(
                app.screen().input_text("id:chat-input")?,
                Some("keep this draft")
            );
            assert!(app.screen().enabled("id:chat-send")?);
        }
        assert_eq!(app.screen().dialogs().len(), 2);
        Ok(())
    }

    #[test]
    fn session_control_secondary_sheets_open_and_dismiss_cleanly() -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ControlsFixture>());
        config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
        config.environment.locale_settings.languages =
            nsh_core::platform::Languages::one(config.environment.locale);
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-model-trigger")?;
        app.wait_for("Claude  ·  Workbench")?;
        app.press("id:chat-model-trigger")?;
        app.wait_for("id:chat-model-opus")?;
        assert_eq!(app.screen().count("id:chat-model-opus")?, 1);
        let selected = "id:chat-model-sonnet";
        assert_eq!(
            app.screen().accessibility_state(selected)?.checked,
            Some(nsh_core::Checked::True)
        );
        assert!(app.screen().layout(selected)?.unwrap().bounds.size.height >= px(66.));
        assert!(
            app.screen()
                .layout("id:chat-model-menu-close")?
                .unwrap()
                .bounds
                .size
                .width
                >= px(48.)
        );
        app.press("id:chat-model-opus")?;
        app.wait(Duration::from_millis(350))?;
        assert_eq!(app.screen().count("id:chat-model-opus")?, 0);
        app.wait_for("id:chat-model-trigger >> text:Claude Opus")?;
        app.press("id:chat-effort-trigger")?;
        app.wait_for("id:chat-effort-low")?;
        assert!(app.shows("低"));
        app.press("id:chat-effort-default")?;
        app.wait(Duration::from_millis(350))?;
        assert_eq!(app.screen().count("id:chat-effort-low")?, 0);
        app.wait_for("id:chat-effort-trigger >> text:默认")?;
        app.press("id:chat-permission-trigger")?;
        app.wait_for("id:chat-permission-full-access")?;
        assert!(app.shows("文件编辑直接允许，其他操作按需审批"));
        app.press("id:chat-permission-menu-close")?;
        app.wait(Duration::from_millis(350))?;
        assert_eq!(app.screen().count("id:chat-permission-full-access")?, 0);
        Ok(())
    }
}
