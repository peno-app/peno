//! Session options and commands. Only expose choices advertised by the desktop.
use super::*;
use crate::ui::{
    ICON_CHECK, ICON_CHEVRON_RIGHT, ICON_FOLDER, ICON_RETRY, ICON_SHIELD_CHECK, ICON_SPARK,
    feedback_ms, icon_control, row_control,
};
use nsh_core::element::AnyElement;

const MODEL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5"/></svg>"#;
const EFFORT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12h5l3-9 4 18 3-9h5"/></svg>"#;
const ICON_SHIELD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></svg>"#;
const ICON_EDIT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>"#;
const ICON_SHIELD_ALERT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4M12 16h.01"/></svg>"#;

const ICON_CHEVRON_LEFT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 6-6 6 6 6"/></svg>"#;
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

fn option_summary_row(
    id: &'static str,
    leading: AnyElement,
    label: impl Fn() -> String + 'static,
    value: impl Fn() -> String + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .child(
            row_control(id)
                .w_full()
                .min_h(px(58.))
                .px_3()
                .gap_3()
                .rounded_xl()
                .disabled(disabled)
                .on_press(on_press)
                .child(leading)
                .child(text(label).flex_1().min_w_0().text_base().text_color(INK))
                .child(
                    text(value)
                        .test_id(&format!("{id}-value"))
                        .flex_shrink(1.)
                        .min_w_0()
                        .truncate()
                        .text_size(px(15.))
                        .text_color(MUTED),
                )
                .child(icon(ICON_CHEVRON_RIGHT, 18., MUTED)),
        )
        .child(
            view()
                .w_full()
                .px_3()
                .child(view().w_full().h(px(1.)).bg(BORDER)),
        )
}

pub(super) fn option_radio(
    test_id: String,
    checked: impl Fn() -> bool + Copy + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    title: impl Fn() -> String + Copy + 'static,
    description: impl Fn() -> String + Copy + 'static,
    leading: Option<&'static str>,
    on_pick: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .child(
            nsh_base::radio()
                .test_id(&test_id)
                .checked(checked)
                .disabled(disabled)
                .on_change(move |_: &bool| on_pick())
                .w_full()
                .min_h(px(64.))
                .px_4()
                .py_3()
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
                .when_some(leading, |v, mark| v.child(icon(mark, 20., MUTED)))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            text(title)
                                .min_w_0()
                                .truncate()
                                .text_base()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(INK),
                        )
                        .child(when(
                            move || !description().is_empty(),
                            move || {
                                text(description)
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(MUTED)
                            },
                        )),
                )
                .child(when(checked, || icon(ICON_CHECK, 20., BLUE))),
        )
        .child(
            view()
                .w_full()
                .px_4()
                .child(view().w_full().h(px(1.)).bg(BORDER)),
        )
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

    pub(super) fn has_options(self) -> bool {
        self.has_controls() || self.current.with(|s| s.as_ref().is_some_and(|s| s.draft))
    }

    pub(super) fn open_options(self, page: OptionsPage) {
        dismiss_keyboard();
        self.show_options_page(page);
        self.sheet_open.set(true);
    }

    pub(super) fn show_options_page(self, page: OptionsPage) {
        if page == OptionsPage::Model
            && let Some(session) = self.current.get_untracked()
        {
            self.request(Command::RefreshModels {
                session: session.id,
                force: false,
            });
        }
        self.options_page.set(page);
    }

    pub(super) fn close_options(self) {
        self.sheet_open.set(false);
        self.options_page.set(OptionsPage::Home);
    }

    fn options_title(page: OptionsPage) -> &'static str {
        match page {
            OptionsPage::Home => tr("Chat options", "聊天选项"),
            OptionsPage::Workspace => i18n::workspace(),
            OptionsPage::Agent => i18n::agent(),
            OptionsPage::Model => tr("Model", "模型"),
            OptionsPage::Effort => tr("Reasoning effort", "思考强度"),
            OptionsPage::Permission => tr("Permissions", "权限"),
        }
    }

    fn options_header(self) -> impl IntoElement {
        let page = move || self.options_page.get();
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap_1()
            .pl(px(6.))
            .pb_3()
            .child(when(
                move || page() != OptionsPage::Home,
                move || {
                    icon_control("chat-options-back")
                        .accessibility_label(tr("Back", "返回"))
                        .on_press(move || self.show_options_page(OptionsPage::Home))
                        .child(icon(ICON_CHEVRON_LEFT, 20., INK))
                },
            ))
            .child(
                text(move || Self::options_title(page()))
                    .role(AccessibilityRole::Header)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .child(
                row_control("chat-sheet-done")
                    .min_w_12()
                    .px_2()
                    .justify_center()
                    .rounded_xl()
                    .accessibility_label(tr("Done", "完成"))
                    .on_press(move || self.close_options())
                    .child(
                        text(|| tr("Done", "完成"))
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(BLUE),
                    ),
            )
    }

    pub(super) fn model_summary(self) -> String {
        self.controls.with(|c| {
            c.model
                .as_ref()
                .map(|m| match &m.credit_multiplier {
                    Some(multiplier) => format!("{} · {multiplier}", m.name),
                    None => m.name.clone(),
                })
                .unwrap_or_else(|| tr("Default", "默认").to_owned())
        })
    }

    pub(super) fn effort_summary(self) -> String {
        self.controls.with(|c| match &c.effort {
            Some(id) => c
                .effort_options
                .iter()
                .find(|option| option.id == *id)
                .map(|option| effort_display_name(&option.id, &option.name))
                .unwrap_or_else(|| effort_display_name(id, id)),
            None => tr("Default", "默认").to_owned(),
        })
    }

    pub(super) fn permission_summary(self) -> String {
        self.controls.with(|c| permission_label(&c.permission_mode))
    }

    fn options_disabled(self) -> impl Fn() -> bool + Copy + 'static {
        move || self.pending.get() || self.phase.get() != Phase::Online
    }

    fn options_home(self) -> impl IntoElement {
        let disabled = self.options_disabled();
        let draft = move || self.current.with(|s| s.as_ref().is_some_and(|s| s.draft));
        let models = move || self.controls.with(|c| !c.models.is_empty());
        let efforts = move || {
            self.controls
                .with(|c| c.allow_default_effort || !c.effort_options.is_empty())
        };
        let permissions = move || self.controls.with(|c| !c.permission_modes.is_empty());
        scroll()
            .test_id("chat-options-home")
            .w_full()
            .max_h(move || window().height * 0.72)
            .child(
                view()
                    .w_full()
                    .pt_1()
                    .pb_4()
                    .child(when(draft, move || {
                        option_summary_row(
                            "chat-options-workspace",
                            icon(ICON_FOLDER, 20., MUTED).into_element(),
                            || i18n::workspace().to_owned(),
                            move || self.workspace.get(),
                            disabled,
                            move || self.show_options_page(OptionsPage::Workspace),
                        )
                    }))
                    .child(when(draft, move || {
                        option_summary_row(
                            "chat-options-agent",
                            view()
                                .flex_none()
                                .size(px(20.))
                                .items_center()
                                .justify_center()
                                .child(rows::agent_mark(self, 20.))
                                .into_element(),
                            || i18n::agent().to_owned(),
                            move || {
                                self.current.with(|s| {
                                    s.as_ref().map(|s| s.agent.clone()).unwrap_or_default()
                                })
                            },
                            disabled,
                            move || self.show_options_page(OptionsPage::Agent),
                        )
                    }))
                    .child(when(models, move || {
                        option_summary_row(
                            "chat-options-model",
                            icon(MODEL, 20., MUTED).into_element(),
                            || tr("Model", "模型").to_owned(),
                            move || self.model_summary(),
                            disabled,
                            move || self.show_options_page(OptionsPage::Model),
                        )
                    }))
                    .child(when(efforts, move || {
                        option_summary_row(
                            "chat-options-effort",
                            icon(EFFORT, 20., MUTED).into_element(),
                            || tr("Reasoning effort", "思考强度").to_owned(),
                            move || self.effort_summary(),
                            disabled,
                            move || self.show_options_page(OptionsPage::Effort),
                        )
                    }))
                    .child(when(permissions, move || {
                        option_summary_row(
                            "chat-options-permission",
                            icon(ICON_SHIELD_CHECK, 20., MUTED).into_element(),
                            || tr("Permissions", "权限").to_owned(),
                            move || self.permission_summary(),
                            disabled,
                            move || self.show_options_page(OptionsPage::Permission),
                        )
                    })),
            )
    }

    fn options_model_page(self) -> impl IntoElement {
        let disabled = self.options_disabled();
        scroll()
            .test_id("chat-options-models")
            .w_full()
            .pb_4()
            .max_h(move || window().height * 0.72)
            .child(
                view()
                    .w_full()
                    .child(
                        nsh_base::radio_group()
                            .w_full()
                            .accessibility_label(tr("Model", "模型"))
                            .child(each(
                                move || self.controls.with(|c| c.models.clone()),
                                |model: &ModelOption| (model.provider.clone(), model.id.clone()),
                                move |model, _| {
                                    let test_id =
                                        format!("chat-model-{}", model.get_untracked().id);
                                    let checked = move || {
                                        model.with(|m| {
                                            self.controls.with(|c| {
                                                c.model.as_ref().is_some_and(|chosen| {
                                                    chosen.id == m.id
                                                        && chosen.provider == m.provider
                                                })
                                            })
                                        })
                                    };
                                    let title = move || {
                                        let m = model.get();
                                        match &m.credit_multiplier {
                                            Some(multiplier) => {
                                                format!("{} · {multiplier}", m.name)
                                            }
                                            None => m.name.clone(),
                                        }
                                    };
                                    let description = move || {
                                        let m = model.get();
                                        if m.id == "default" {
                                            tr("Use the agent’s default", "使用智能体默认模型")
                                                .to_owned()
                                        } else {
                                            m.provider.unwrap_or_default()
                                        }
                                    };
                                    option_radio(
                                        test_id,
                                        checked,
                                        disabled,
                                        title,
                                        description,
                                        Some(MODEL),
                                        move || {
                                            self.set_model(model.get_untracked());
                                            self.show_options_page(OptionsPage::Home);
                                        },
                                    )
                                },
                            )),
                    )
                    .child(
                        row_control("chat-model-refresh")
                            .w_full()
                            .min_h(px(56.))
                            .mt_1()
                            .px_4()
                            .gap_3()
                            .rounded_xl()
                            .disabled(disabled)
                            .on_press(move || {
                                if let Some(session) = self.current.get_untracked() {
                                    self.request(Command::RefreshModels {
                                        session: session.id,
                                        force: true,
                                    });
                                }
                            })
                            .child(icon(ICON_RETRY, 20., MUTED))
                            .child(
                                text(|| tr("Refresh models", "刷新模型"))
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(INK),
                            ),
                    ),
            )
    }

    fn options_effort_page(self) -> impl IntoElement {
        let disabled = self.options_disabled();
        scroll()
            .test_id("chat-options-efforts")
            .w_full()
            .pb_4()
            .max_h(move || window().height * 0.72)
            .child(
                nsh_base::radio_group()
                    .w_full()
                    .accessibility_label(tr("Reasoning effort", "思考强度"))
                    .child(when(
                        move || self.controls.with(|c| c.allow_default_effort),
                        move || {
                            option_radio(
                                "chat-effort-default".into(),
                                move || self.controls.with(|c| c.effort.is_none()),
                                disabled,
                                || tr("Default", "默认").to_owned(),
                                || {
                                    tr("Use the model’s default", "使用模型默认的思考深度")
                                        .to_owned()
                                },
                                None,
                                move || {
                                    self.set_effort(None);
                                    self.show_options_page(OptionsPage::Home);
                                },
                            )
                        },
                    ))
                    .child(each(
                        move || self.controls.with(|c| c.effort_options.clone()),
                        |opt: &probe::app::EffortOption| opt.id.clone(),
                        move |option, _| {
                            let id = option.get_untracked().id;
                            let test_id = format!("chat-effort-{id}");
                            let checked = move || {
                                option.with(|o| {
                                    self.controls.with(|c| c.effort.as_ref() == Some(&o.id))
                                })
                            };
                            let title =
                                move || option.with(|o| effort_display_name(&o.id, &o.name));
                            let description = move || {
                                effort_hint_for(&option.get_untracked().id)
                                    .map(str::to_owned)
                                    .unwrap_or_default()
                            };
                            option_radio(
                                test_id,
                                checked,
                                disabled,
                                title,
                                description,
                                Some(EFFORT),
                                move || {
                                    self.set_effort(Some(option.get_untracked().id));
                                    self.show_options_page(OptionsPage::Home);
                                },
                            )
                        },
                    )),
            )
    }

    fn options_permission_page(self) -> impl IntoElement {
        let disabled = self.options_disabled();
        scroll()
            .test_id("chat-options-permissions")
            .w_full()
            .pb_4()
            .max_h(move || window().height * 0.72)
            .child(
                nsh_base::radio_group()
                    .w_full()
                    .accessibility_label(tr("Permissions", "权限"))
                    .child(each(
                        move || self.controls.with(|c| c.permission_modes.clone()),
                        |mode| mode.clone(),
                        move |mode, _| {
                            let id = mode.get_untracked();
                            let test_id = format!("chat-permission-{id}");
                            let checked =
                                move || self.controls.with(|c| c.permission_mode == mode.get());
                            let title = move || permission_label(&mode.get());
                            let description = move || {
                                permission_description(&mode.get_untracked())
                                    .map(str::to_owned)
                                    .unwrap_or_default()
                            };
                            let leading = permission_icon(&id);
                            option_radio(
                                test_id,
                                checked,
                                disabled,
                                title,
                                description,
                                Some(leading),
                                move || {
                                    self.set_permission_mode(mode.get_untracked());
                                    self.show_options_page(OptionsPage::Home);
                                },
                            )
                        },
                    )),
            )
    }

    pub(super) fn session_sheet(self) -> impl IntoElement {
        sheet_body()
            .test_id("chat-options-sheet")
            .child(self.options_header())
            .child(when(
                move || self.options_page.get() == OptionsPage::Home,
                move || self.options_home(),
            ))
            .child(when(
                move || self.options_page.get() == OptionsPage::Workspace,
                move || self.options_workspace_page(),
            ))
            .child(when(
                move || self.options_page.get() == OptionsPage::Agent,
                move || self.options_agent_page(),
            ))
            .child(when(
                move || self.options_page.get() == OptionsPage::Model,
                move || self.options_model_page(),
            ))
            .child(when(
                move || self.options_page.get() == OptionsPage::Effort,
                move || self.options_effort_page(),
            ))
            .child(when(
                move || self.options_page.get() == OptionsPage::Permission,
                move || self.options_permission_page(),
            ))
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

fn permission_icon(mode: &str) -> &'static str {
    match mode {
        "accept-edits" => ICON_EDIT,
        "auto" => ICON_SPARK,
        "full-access" => ICON_SHIELD_ALERT,
        _ => ICON_SHIELD,
    }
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
    fn permission_modes_use_distinct_icons() {
        let icons = ["ask", "accept-edits", "auto", "full-access"].map(permission_icon);
        for (index, icon) in icons.iter().enumerate() {
            assert!(!icon.is_empty());
            assert!(
                icons[index + 1..].iter().all(|other| other != icon),
                "permission icons must differ: {icons:?}"
            );
        }
    }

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
                credit_multiplier: None,
            }),
            models: vec![
                ModelOption {
                    id: "sonnet".into(),
                    name: "Claude Sonnet".into(),
                    provider: None,
                    credit_multiplier: None,
                },
                ModelOption {
                    id: "opus".into(),
                    name: "Claude Opus".into(),
                    provider: None,
                    credit_multiplier: Some("0.30x".into()),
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
                    credit_multiplier: None,
                }),
                models: vec![ModelOption {
                    id: "sonnet".into(),
                    name: "Claude Sonnet".into(),
                    provider: None,
                    credit_multiplier: None,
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
            view()
                .flex_1()
                .child(chat.conversation())
                .child(text(move || sent.get()).test_id("sent-refresh"))
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ModelRefreshFixture>());
        config.environment.reduce_motion = true;
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-options-pill")?;
        app.press("id:chat-options-pill")?;
        app.wait_for("id:chat-options-home")?;
        app.press("id:chat-options-model")?;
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
        app.wait_for("id:chat-input")?;
        app.type_text("id:chat-input", "keep this draft")?;
        assert!(!app.screen().matches(notice)?);
        for (mode, warning) in [
            ("accept-edits", "Auto accept edits:"),
            ("auto", "Auto-review:"),
            ("full-access", "Full access:"),
            ("ask", ""),
        ] {
            app.press("id:chat-options-pill")?;
            app.wait_for("id:chat-options-home")?;
            app.press("id:chat-options-permission")?;
            app.wait_for("id:chat-permission-full-access")?;
            if mode == "full-access" {
                app.on_dialog(|_| DialogAnswer::Press("Cancel".into()));
                app.press("id:chat-permission-full-access")?;
                app.wait_for("id:chat-options-home")?;
                assert_eq!(app.screen().dialogs().len(), 1);
                app.press("id:chat-options-permission")?;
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
            app.wait_for("id:chat-options-home")?;
            app.press("id:chat-sheet-done")?;
            app.wait_for_gone("id:chat-options-sheet", Duration::from_secs(2))?;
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
    fn long_model_name_stays_inside_the_composer_pill() -> Result<(), String> {
        #[component]
        fn LongModelFixture() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home]));
            chat.phase.set(Phase::Online);
            chat.workspace.set("beta-api".into());
            chat.capabilities.update(|c| c.controls = true);
            chat.current.set(Some(Session {
                id: 7,
                title: "New Session".into(),
                agent: "OpenCode".into(),
                agent_id: Some("opencode".into()),
                last_message: None,
                status: Status::Idle,
                writable: true,
                pinned: false,
                draft: true,
                updated_at_ms: None,
            }));
            let long =
                "magpie / DeepSeek V4.1 Flash Eco 1214 · Open Design System Very Long Model Name";
            chat.controls.set(SessionControls {
                model: Some(ModelOption {
                    id: "long".into(),
                    name: long.into(),
                    provider: None,
                    credit_multiplier: None,
                }),
                models: vec![ModelOption {
                    id: "long".into(),
                    name: long.into(),
                    provider: None,
                    credit_multiplier: None,
                }],
                effort: None,
                effort_options: vec![],
                allow_default_effort: false,
                permission_mode: "ask".into(),
                permission_modes: vec!["ask".into()],
            });
            view().flex_1().child(chat.conversation())
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<LongModelFixture>());
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-options-pill")?;
        let composer = app.screen().layout("id:chat-composer")?.unwrap().bounds;
        let pill = app.screen().layout("id:chat-options-pill")?.unwrap();
        assert!(
            pill.bounds.right() <= composer.right(),
            "model pill overflows composer: pill={pill:?} composer={composer:?}"
        );
        assert!(
            pill.bounds.size.width <= px(230.),
            "pill too wide: {pill:?}"
        );
        let label = app
            .screen()
            .layout("id:chat-options-pill >> id:chat-pill-label")?
            .unwrap();
        assert!(
            label.bounds.right() <= pill.bounds.right() + px(1.),
            "model label overflows pill: label={label:?} pill={pill:?}"
        );
        app.press("id:chat-options-pill")?;
        app.wait_for("id:chat-options-home")?;
        let row = app
            .screen()
            .layout("id:chat-options-model")?
            .unwrap()
            .bounds;
        let value = app.screen().layout("id:chat-options-model-value")?.unwrap();
        assert!(
            value.bounds.right() <= row.right() + px(1.),
            "model value overflows options row: value={value:?} row={row:?}"
        );
        app.press("id:chat-options-model")?;
        app.wait_for("id:chat-model-long")?;
        let option = app.screen().layout("id:chat-model-long")?.unwrap();
        assert!(!option.clipped, "long model option clipped: {option:?}");
        Ok(())
    }

    #[test]
    fn session_control_secondary_sheets_open_and_dismiss_cleanly() -> Result<(), String> {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ControlsFixture>());
        config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
        config.environment.locale_settings.languages =
            nsh_core::platform::Languages::one(config.environment.locale);
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-options-pill")?;
        app.wait_for("id:chat-pill-agent-icon")?;
        app.wait_for("id:chat-options-pill >> text:Claude Sonnet · 高")?;
        let pill = app.screen().layout("id:chat-options-pill")?.unwrap();
        assert!(
            pill.bounds.size.width < px(220.),
            "short model pill should hug its label: {pill:?}"
        );
        app.press("id:chat-options-pill")?;
        app.wait_for("id:chat-options-home")?;
        assert!(app.shows("聊天选项"));
        assert!(!app.screen().matches("id:chat-options-back")?);
        let title = app.screen().layout("text:聊天选项")?.unwrap();
        assert!(
            title.bounds.origin.x <= px(30.),
            "options title should start at the sheet leading edge: {title:?}"
        );
        assert!(app.shows("模型"));
        app.press("id:chat-options-model")?;
        app.wait_for("id:chat-model-opus")?;
        assert_eq!(app.screen().count("id:chat-model-opus")?, 1);
        let selected = "id:chat-model-sonnet";
        assert_eq!(
            app.screen().accessibility_state(selected)?.checked,
            Some(nsh_core::Checked::True)
        );
        assert!(app.screen().layout(selected)?.unwrap().bounds.size.height >= px(64.));
        app.press("id:chat-model-opus")?;
        app.wait_for("id:chat-options-home")?;
        app.wait_for("id:chat-options-model >> text:Claude Opus · 0.30x")?;
        app.press("id:chat-options-effort")?;
        app.wait_for("id:chat-effort-low")?;
        assert!(app.shows("低"));
        app.press("id:chat-effort-default")?;
        app.wait_for("id:chat-options-home")?;
        app.wait_for("id:chat-options-effort >> text:默认")?;
        app.press("id:chat-options-permission")?;
        app.wait_for("id:chat-permission-full-access")?;
        assert!(app.shows("文件编辑直接允许，其他操作按需审批"));
        app.press("id:chat-options-back")?;
        app.wait_for("id:chat-options-home")?;
        assert_eq!(app.screen().count("id:chat-permission-full-access")?, 0);
        app.press("id:chat-sheet-done")?;
        app.wait_for_gone("id:chat-options-sheet", Duration::from_secs(2))?;
        Ok(())
    }
}
