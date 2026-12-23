//! Composer "+" menu: file attachments plus skills/commands pickers.

use super::*;

use nsh_core::keymap::When;

const ADD_MENU_WIDTH: f32 = 280.0;
const ADD_PICKER_WIDTH: f32 = 400.0;
const ADD_LIST_MAX_HEIGHT: f32 = 240.0;
const ADD_LIST_PADDING: f32 = 4.0;
const ADD_LIST_GAP: f32 = 1.0;
const ADD_ROW_HEIGHT: f32 = 32.0;
const ADD_COMMAND_LIMIT: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
enum AddPage {
    Root,
    Skills,
    Commands,
}

fn tooltip_bubble(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(label)
                .text_size(px(11.0))
                .text_color(move || theme().foreground),
        )
}

pub(super) fn add_menu(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
    input_ref: ElementRef,
) -> impl IntoElement {
    let draft_sig = session.draft;
    let open = signal(false);
    let page = signal(AddPage::Root);
    let query = signal(String::new());
    let highlight = signal(0usize);
    let scroll_ref = element_ref();
    let scroll_offset = signal(0.0f32);
    let hover_pos = signal(Option::<(f32, f32)>::None);
    let owner = Owner::current();

    effect(move || {
        if !open.get() {
            return;
        }
        let current = page.get();
        let options = |repeat: bool| KeyOptions {
            when: When::Always,
            repeat,
            for_focus: true,
            ..Default::default()
        };
        on_key_with("escape", options(false), move |_| {
            if page.get_untracked() == AddPage::Root {
                open.set(false);
            } else {
                page.set(AddPage::Root);
                query.set(String::new());
                highlight.set(0);
                hover_pos.set(None);
            }
        });
        if current == AddPage::Root {
            on_key_with("down", options(true), move |_| {
                highlight.update(|index| *index = (*index + 1) % 3);
            });
            on_key_with("up", options(true), move |_| {
                highlight.update(|index| *index = if *index == 0 { 2 } else { *index - 1 });
            });
            on_key_with("enter", options(false), move |_| {
                let index = highlight.get_untracked().min(2);
                activate_root(
                    index, store, notice, draft_sig, open, page, query, highlight, hover_pos, owner,
                );
            });
            return;
        }
        let count = page_items(store, session, current, &query.get()).len();
        if count == 0 {
            return;
        }
        let on_pick = move || {
            pick_highlighted(
                store, session, draft_sig, input_ref, open, page, query, highlight, owner,
            );
        };
        on_key_with("tab", options(false), move |_| on_pick());
        on_key_with("enter", options(false), move |_| on_pick());
        on_key_with("down", options(true), move |_| {
            highlight.update(|index| {
                let current = (*index).min(count - 1);
                *index = (current + 1) % count;
            });
        });
        on_key_with("up", options(true), move |_| {
            highlight.update(|index| {
                let current = (*index).min(count - 1);
                *index = if current == 0 { count - 1 } else { current - 1 };
            });
        });
    });

    effect(move || {
        if !open.get() {
            return;
        }
        let current = page.get();
        if current == AddPage::Root {
            return;
        }
        let items = page_items(store, session, current, &query.get());
        if items.is_empty() {
            return;
        }
        let selected = highlight.get().min(items.len() - 1);
        let (rows, content_height) = page_layout(&items, current == AddPage::Commands);
        let viewport = content_height.min(ADD_LIST_MAX_HEIGHT);
        let (top, bottom) = rows[selected];
        let offset = scroll_offset.get_untracked();
        let mut target = offset;
        if top < offset {
            target = top;
        } else if bottom > offset + viewport {
            target = bottom - viewport;
        }
        let max_offset = (content_height - viewport).max(0.0);
        let target = target.clamp(0.0, max_offset);
        if (target - offset).abs() > 0.5 {
            scroll_offset.set(target);
            scroll_ref.scroll_to_offset(px(target), false);
        }
    });

    popover()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    page.set(AddPage::Root);
                    query.set(String::new());
                    highlight.set(0);
                    hover_pos.set(None);
                    scroll_offset.set(0.0);
                }
            }
        })
        .on_cancel(move || {
            if page.get_untracked() == AddPage::Root {
                open.set(false);
            } else {
                page.set(AddPage::Root);
                query.set(String::new());
                highlight.set(0);
                hover_pos.set(None);
            }
        })
        .placement(Placement::Top)
        .align(Align::Start)
        .offset(Points(8.0))
        .margin(Points(8.0))
        .close_on_escape(false)
        .test_id("composer-add-popover")
        .trigger(add_trigger(open))
        .child(add_panel(
            store,
            session,
            notice,
            draft_sig,
            input_ref,
            open,
            page,
            query,
            highlight,
            hover_pos,
            scroll_ref,
            scroll_offset,
            owner,
        ))
}

fn add_trigger(open: Signal<bool>) -> impl IntoElement {
    button()
        .test_id("composer-add")
        .accessibility_label(move || Some(SharedString::from(tr("Add to message", "添加到消息"))))
        .flex_none()
        .w(px(QUIET_TRIGGER_HEIGHT))
        .h(px(QUIET_TRIGGER_HEIGHT))
        .rounded(px(QUIET_TRIGGER_RADIUS))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(quiet_trigger_border(move || open.get()))
        .bg(quiet_trigger_bg(move || open.get()))
        .hover(quiet_trigger_hover(move || open.get()))
        .transition_colors()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .active(|s| s.opacity(0.65))
        .tooltip(tooltip().child(tooltip_bubble(move || tr("Add to message", "添加到消息"))))
        .child(
            view()
                .text_color(move || theme().muted_foreground)
                .child(icon(PLUS_ICON)),
        )
}

#[allow(clippy::too_many_arguments)]
fn add_panel(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
    draft_sig: Signal<ComposerDraft>,
    input_ref: ElementRef,
    open: Signal<bool>,
    page: Signal<AddPage>,
    query: Signal<String>,
    highlight: Signal<usize>,
    hover_pos: Signal<Option<(f32, f32)>>,
    scroll_ref: ElementRef,
    scroll_offset: Signal<f32>,
    owner: Owner,
) -> impl IntoElement {
    view()
        .test_id("composer-add-panel")
        .w(move || {
            if page.get() == AddPage::Root {
                px(ADD_MENU_WIDTH)
            } else {
                px(ADD_PICKER_WIDTH)
            }
        })
        .flex_col()
        .rounded(px(12.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.55))
        .bg(move || theme().card)
        .shadow_md()
        .child(dynamic(move || {
            let current = page.get();
            if current == AddPage::Root {
                root_page(
                    store, session, notice, draft_sig, open, page, query, highlight, hover_pos,
                    owner,
                )
                .into_element()
            } else {
                picker_page(
                    store,
                    session,
                    draft_sig,
                    input_ref,
                    open,
                    page,
                    current,
                    query,
                    highlight,
                    hover_pos,
                    scroll_ref,
                    scroll_offset,
                    owner,
                )
                .into_element()
            }
        }))
}

#[allow(clippy::too_many_arguments)]
fn root_page(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
    draft_sig: Signal<ComposerDraft>,
    open: Signal<bool>,
    page: Signal<AddPage>,
    query: Signal<String>,
    highlight: Signal<usize>,
    hover_pos: Signal<Option<(f32, f32)>>,
    owner: Owner,
) -> impl IntoElement {
    let skill_count = composer_catalog(store, session).skills.len();
    let skill_detail = if skill_count > 0 {
        skill_count.to_string()
    } else {
        String::new()
    };
    let selected = highlight.get().min(2);
    view()
        .role(AccessibilityRole::Menu)
        .w_full()
        .p(px(4.0))
        .flex_col()
        .gap(px(1.0))
        .child(add_menu_row(
            "add-menu-files",
            PAPERCLIP_ICON,
            "Files or images…",
            "文件或图片…",
            String::new(),
            false,
            selected == 0,
            0,
            highlight,
            hover_pos,
            move || {
                activate_root(
                    0, store, notice, draft_sig, open, page, query, highlight, hover_pos, owner,
                );
            },
        ))
        .child(
            view()
                .w_full()
                .h(px(1.0))
                .my(px(4.0))
                .bg(move || theme().border.opacity(0.35)),
        )
        .child(add_menu_row(
            "add-menu-skills",
            SKILL_ICON,
            "Skills",
            "技能",
            skill_detail,
            true,
            selected == 1,
            1,
            highlight,
            hover_pos,
            move || {
                activate_root(
                    1, store, notice, draft_sig, open, page, query, highlight, hover_pos, owner,
                );
            },
        ))
        .child(add_menu_row(
            "add-menu-commands",
            TERMINAL_ICON,
            "Commands",
            "命令",
            String::new(),
            true,
            selected == 2,
            2,
            highlight,
            hover_pos,
            move || {
                activate_root(
                    2, store, notice, draft_sig, open, page, query, highlight, hover_pos, owner,
                );
            },
        ))
}

#[allow(clippy::too_many_arguments)]
fn activate_root(
    index: usize,
    store: Store,
    notice: Signal<Option<String>>,
    draft_sig: Signal<ComposerDraft>,
    open: Signal<bool>,
    page: Signal<AddPage>,
    query: Signal<String>,
    highlight: Signal<usize>,
    hover_pos: Signal<Option<(f32, f32)>>,
    owner: Owner,
) {
    match index {
        0 => {
            open.set(false);
            pick_attachments(owner, store, draft_sig, notice);
        }
        1 => {
            page.set(AddPage::Skills);
            query.set(String::new());
            highlight.set(0);
            hover_pos.set(None);
        }
        _ => {
            page.set(AddPage::Commands);
            query.set(String::new());
            highlight.set(0);
            hover_pos.set(None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_menu_row(
    test_id: &'static str,
    icon_svg: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
    detail: String,
    chevron: bool,
    selected: bool,
    index: usize,
    highlight: Signal<usize>,
    hover_pos: Signal<Option<(f32, f32)>>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let has_detail = !detail.is_empty();
    button()
        .test_id(test_id)
        .role(AccessibilityRole::Menuitem)
        .selected(selected)
        .w_full()
        .h(px(ADD_ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .bg(move || {
            if selected {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_mouse_move(move |event: &MouseEvent| {
            let pos = (event.page_position.x.0, event.page_position.y.0);
            if hover_pos.get_untracked() != Some(pos) {
                hover_pos.set(Some(pos));
                if highlight.get_untracked() != index {
                    highlight.set(index);
                }
            }
        })
        .on_press(on_press)
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(icon(icon_svg)),
        )
        .child(
            text(move || tr(label_en, label_zh))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(when(
            move || has_detail,
            move || {
                text(detail.clone())
                    .flex_none()
                    .text_size(px(10.5))
                    .text_color(move || theme().muted_foreground)
            },
        ))
        .child(when(
            move || chevron,
            move || {
                view()
                    .flex_none()
                    .text_color(move || theme().muted_foreground)
                    .child(
                        svg(ImageSrc::svg_markup(CHEVRON_RIGHT_ICON))
                            .flex_none()
                            .w(px(12.0))
                            .h(px(12.0)),
                    )
            },
        ))
}

#[allow(clippy::too_many_arguments)]
fn picker_page(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    input_ref: ElementRef,
    open: Signal<bool>,
    page: Signal<AddPage>,
    current: AddPage,
    query: Signal<String>,
    highlight: Signal<usize>,
    hover_pos: Signal<Option<(f32, f32)>>,
    scroll_ref: ElementRef,
    scroll_offset: Signal<f32>,
    owner: Owner,
) -> impl IntoElement {
    let (title_en, title_zh, placeholder_en, placeholder_zh) = if current == AddPage::Skills {
        ("Skills", "技能", "Search skills…", "搜索技能…")
    } else {
        ("Commands", "命令", "Search commands…", "搜索命令…")
    };
    view()
        .w_full()
        .flex_col()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(6.0))
                .pt(px(6.0))
                .pb(px(4.0))
                .child(
                    button()
                        .test_id("add-menu-back")
                        .accessibility_label(move || Some(SharedString::from(tr("Back", "返回"))))
                        .flex_none()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(move || theme().accent))
                        .active(|s| s.opacity(0.65))
                        .on_press(move || {
                            page.set(AddPage::Root);
                            query.set(String::new());
                            highlight.set(0);
                            hover_pos.set(None);
                        })
                        .child(
                            view()
                                .text_color(move || theme().muted_foreground)
                                .child(icon(ARROW_LEFT_ICON)),
                        ),
                )
                .child(
                    text(move || tr(title_en, title_zh))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .truncate(),
                ),
        )
        .child(
            view().w_full().px(px(6.0)).pb(px(4.0)).child(
                view()
                    .w_full()
                    .h(px(30.0))
                    .px(px(8.0))
                    .flex_row()
                    .items_center()
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(move || theme().border.opacity(0.45))
                    .bg(move || theme().background)
                    .child(
                        input()
                            .test_id("add-menu-search")
                            .auto_focus(true)
                            .w_full()
                            .h(px(26.0))
                            .text_size(px(12.0))
                            .text_color(move || theme().foreground)
                            .placeholder_color(move || {
                                nsh_core::element::color(theme().muted_foreground)
                            })
                            .placeholder(move || tr(placeholder_en, placeholder_zh))
                            .value(move || query.get())
                            .submit_behavior(SubmitBehavior::Submit)
                            .auto_capitalize(AutoCapitalize::None)
                            .auto_correct(false)
                            .bg(AdaptiveColor::TRANSPARENT)
                            .on_change(move |text: &str| {
                                query.set(text.to_owned());
                                highlight.set(0);
                                hover_pos.set(None);
                                scroll_offset.set(0.0);
                            })
                            .on_submit(move |_: &str| {
                                pick_highlighted(
                                    store, session, draft_sig, input_ref, open, page, query,
                                    highlight, owner,
                                );
                            }),
                    ),
            ),
        )
        .child(dynamic(move || {
            let current = page.get();
            let items = page_items(store, session, current, &query.get());
            if items.is_empty() {
                let message = if current == AddPage::Skills {
                    if query.get().is_empty() {
                        tr("No skills available", "暂无可用技能")
                    } else {
                        tr("No matching skills", "没有匹配的技能")
                    }
                } else {
                    tr("No matching commands", "没有匹配的命令")
                };
                return view()
                    .role(AccessibilityRole::Listbox)
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .child(
                        text(message)
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                    )
                    .into_element();
            }
            let selected = highlight.get().min(items.len() - 1);
            let provider = session.meta.with(|meta| meta.provider);
            let grouped = current == AddPage::Commands;
            let mut last_group: Option<SuggestionGroup> = None;
            let mut list = view()
                .role(AccessibilityRole::Listbox)
                .w_full()
                .flex_col()
                .gap(px(ADD_LIST_GAP))
                .p(px(ADD_LIST_PADDING));
            for (index, item) in items.into_iter().enumerate() {
                let is_selected = index == selected;
                let is_skill = matches!(item, Suggestion::Skill { .. });
                if grouped
                    && let Some(group) = item.group()
                    && last_group != Some(group)
                {
                    list = list.child(suggestion_group_heading(group, "add"));
                    last_group = Some(group);
                }
                let (label, detail) = match &item {
                    Suggestion::Command {
                        name,
                        description,
                        local,
                    } => (
                        format!("/{name}"),
                        if *local {
                            format!("{description} · {}", tr("local", "本地"))
                        } else {
                            description.clone()
                        },
                    ),
                    Suggestion::Skill { name, description } => {
                        (skills::skill_token(provider, name), description.clone())
                    }
                    Suggestion::Mention(_) => (String::new(), String::new()),
                };
                let option_label = if detail.is_empty() {
                    label.clone()
                } else {
                    format!("{label} — {detail}")
                };
                let item_for_press = item.clone();
                list = list.child(
                    button()
                        .test_id(&format!("add-option-{index}"))
                        .selected(is_selected)
                        .accessibility_label(move || Some(SharedString::from(option_label.clone())))
                        .w_full()
                        .h(px(ADD_ROW_HEIGHT))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .bg(move || {
                            if is_selected {
                                theme().accent
                            } else {
                                AdaptiveColor::TRANSPARENT
                            }
                        })
                        .active(|s| s.opacity(0.7))
                        .cursor_pointer()
                        .on_mouse_move(move |event: &MouseEvent| {
                            let pos = (event.page_position.x.0, event.page_position.y.0);
                            if hover_pos.get_untracked() != Some(pos) {
                                hover_pos.set(Some(pos));
                                if highlight.get_untracked() != index {
                                    highlight.set(index);
                                }
                            }
                        })
                        .on_press(move || {
                            apply_picked(
                                session,
                                draft_sig,
                                input_ref,
                                open,
                                owner,
                                &item_for_press,
                            );
                        })
                        .child(when(is_skill, move || {
                            view()
                                .flex_none()
                                .text_color(move || theme().muted_foreground)
                                .child(
                                    svg(ImageSrc::svg_markup(SKILL_ICON))
                                        .flex_none()
                                        .w(px(13.0))
                                        .h(px(13.0)),
                                )
                        }))
                        .child(
                            text(label)
                                .flex_none()
                                .font_family("monospace")
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground)
                                .truncate(),
                        )
                        .child(
                            text(detail)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                                .truncate(),
                        ),
                );
            }
            scroll()
                .element_ref(&scroll_ref)
                .w_full()
                .max_h(px(ADD_LIST_MAX_HEIGHT))
                .on_scroll(move |event: &ScrollEvent| {
                    scroll_offset.set(event.offset.y.0);
                })
                .child(list)
                .into_element()
        }))
}

fn page_items(store: Store, session: SessionModel, page: AddPage, query: &str) -> Vec<Suggestion> {
    match page {
        AddPage::Root => Vec::new(),
        AddPage::Skills => skill_suggestions(store, session, query, true, SKILL_RESULT_LIMIT),
        AddPage::Commands => command_suggestions(store, session, query, ADD_COMMAND_LIMIT),
    }
}

fn page_layout(items: &[Suggestion], grouped: bool) -> (Vec<(f32, f32)>, f32) {
    let mut rows = vec![(0.0, 0.0); items.len()];
    let mut y = ADD_LIST_PADDING;
    let mut placed = false;
    let mut last_group: Option<SuggestionGroup> = None;
    for (index, item) in items.iter().enumerate() {
        if grouped
            && let Some(group) = item.group()
            && last_group != Some(group)
        {
            if placed {
                y += ADD_LIST_GAP;
            }
            y += SUGGESTION_GROUP_HEIGHT;
            placed = true;
            last_group = Some(group);
        }
        if placed {
            y += ADD_LIST_GAP;
        }
        let top = y;
        y += ADD_ROW_HEIGHT;
        rows[index] = (top, y);
        placed = true;
    }
    let height = if items.is_empty() {
        0.0
    } else {
        y + ADD_LIST_PADDING
    };
    (rows, height)
}

#[allow(clippy::too_many_arguments)]
fn pick_highlighted(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    input_ref: ElementRef,
    open: Signal<bool>,
    page: Signal<AddPage>,
    query: Signal<String>,
    highlight: Signal<usize>,
    owner: Owner,
) {
    let current = page.get_untracked();
    if current == AddPage::Root {
        return;
    }
    let items = page_items(store, session, current, &query.get_untracked());
    if items.is_empty() {
        return;
    }
    let index = highlight.get_untracked().min(items.len() - 1);
    apply_picked(session, draft_sig, input_ref, open, owner, &items[index]);
}

fn apply_picked(
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    input_ref: ElementRef,
    open: Signal<bool>,
    owner: Owner,
    item: &Suggestion,
) {
    let provider = session.meta.with(|meta| meta.provider);
    apply_add_suggestion(draft_sig, provider, item, input_ref);
    open.set(false);
    owner.run(|| {
        spawn(async move {
            next_frame().await;
            input_ref.focus();
        });
    });
}

fn pick_attachments(
    owner: Owner,
    store: Store,
    draft_sig: Signal<ComposerDraft>,
    notice: Signal<Option<String>>,
) {
    owner.run(|| {
        spawn(async move {
            let dialog = OpenDialog::files()
                .multiple(true)
                .title(tr("Attach Files", "添加文件"));
            match pick_paths(dialog).await {
                Ok(Some(paths)) => {
                    let workspace = active_workspace_path(store);
                    let mut errors = Vec::new();
                    draft_sig.update(|draft| {
                        for path in paths {
                            if let Err(error) = draft_model::add_path(draft, &workspace, &path) {
                                errors.push(error);
                            }
                        }
                    });
                    if !errors.is_empty() {
                        notice.set(Some(errors.join(" ")));
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    notice.set(Some(if chinese() {
                        format!("无法打开文件选择器：{error}")
                    } else {
                        format!("Couldn't open the file picker: {error}")
                    }));
                }
            }
        });
    });
}
