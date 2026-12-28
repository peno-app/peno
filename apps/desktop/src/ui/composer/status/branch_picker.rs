//! Composer branch picker: switch or create local branches in place.
//!
//! Branch listing and switching run on the daemon through async RPCs so the
//! daemon's `workspace.git` snapshot stays authoritative; reactive state here
//! only tracks the popover, search, selection and the latest reload generation.

use super::super::*;
use super::status_chip_color;
use crate::state::BranchEnvironment;
use nsh_core::keymap::When;
use serde_json::{Value, json};

const BRANCH_LIST_MAX_HEIGHT: f32 = 240.0;
const BRANCH_LIST_PADDING: f32 = 4.0;
const BRANCH_LIST_GAP: f32 = 1.0;
const BRANCH_ROW_HEIGHT: f32 = 32.0;

#[derive(Clone, Copy)]
struct PickerSignals {
    open: Signal<bool>,
    query: Signal<String>,
    highlight: Signal<usize>,
    loading: Signal<bool>,
    branches: Signal<Vec<String>>,
    status: Signal<Option<WorktreeStatus>>,
    load_error: Signal<Option<String>>,
    pending: Signal<bool>,
    error: Signal<Option<String>>,
    copied: Signal<bool>,
    load_generation: Signal<u64>,
    scroll_offset: Signal<f32>,
    git: Signal<Option<GitCheckout>>,
}

#[derive(Clone, Copy)]
struct PickerContext {
    store: Store,
    workspace: WorkspaceModel,
    owner: Owner,
}

/// Prepared picker signals and effects.
///
/// Created where the composer is built (not inside a conditional region) so
/// its effects live as long as the composer: regions may run under a
/// short-lived owner whose cleanups would drop the key bindings.
#[derive(Clone, Copy)]
pub(super) struct BranchPicker {
    ctx: PickerContext,
    state: PickerSignals,
    scroll_ref: ElementRef,
}

pub(super) fn prepare(
    store: Store,
    workspace: WorkspaceModel,
    git: Signal<Option<GitCheckout>>,
) -> BranchPicker {
    let ctx = PickerContext {
        store,
        workspace,
        owner: Owner::current(),
    };
    let scroll_ref = element_ref();
    let state = PickerSignals {
        open: signal(false),
        query: signal(String::new()),
        highlight: signal(0usize),
        loading: signal(false),
        branches: signal(Vec::<String>::new()),
        status: signal(Option::<WorktreeStatus>::None),
        load_error: signal(Option::<String>::None),
        pending: signal(false),
        error: signal(Option::<String>::None),
        copied: signal(false),
        load_generation: signal(0u64),
        scroll_offset: signal(0.0f32),
        git,
    };

    effect(move || {
        if !state.open.get() {
            return;
        }
        let options = selectable_options(state);
        let count = options.len();
        let key_options = |repeat: bool| KeyOptions {
            // The popover lives in its own overlay window on desktop, so the
            // keys must be app-wide and guarded by the open state.
            scope: KeyScope::App,
            when: When::Always,
            repeat,
            for_focus: true,
            ..Default::default()
        };
        if count == 0 {
            return;
        }
        on_key_with("down", key_options(true), move |_| {
            if !state.open.get_untracked() {
                return;
            }
            state
                .highlight
                .update(|index| *index = (*index + 1) % count);
        });
        on_key_with("up", key_options(true), move |_| {
            if !state.open.get_untracked() {
                return;
            }
            state
                .highlight
                .update(|index| *index = if *index == 0 { count - 1 } else { *index - 1 });
        });
        on_key_with("enter", key_options(false), move |_| {
            if !state.open.get_untracked() {
                return;
            }
            pick_highlighted(ctx, state);
        });
    });

    effect(move || {
        if !state.open.get() {
            return;
        }
        let count = selectable_options(state).len();
        if count == 0 {
            return;
        }
        let selected = state.highlight.get().min(count - 1);
        let content = count as f32 * BRANCH_ROW_HEIGHT
            + (count.saturating_sub(1)) as f32 * BRANCH_LIST_GAP
            + BRANCH_LIST_PADDING * 2.0;
        let viewport = content.min(BRANCH_LIST_MAX_HEIGHT);
        let top = BRANCH_LIST_PADDING + selected as f32 * (BRANCH_ROW_HEIGHT + BRANCH_LIST_GAP);
        let bottom = top + BRANCH_ROW_HEIGHT;
        let offset = state.scroll_offset.get_untracked();
        let mut target = offset;
        if top < offset {
            target = top;
        } else if bottom > offset + viewport {
            target = bottom - viewport;
        }
        let max_offset = (content - viewport).max(0.0);
        let target = target.clamp(0.0, max_offset);
        if (target - offset).abs() > 0.5 {
            state.scroll_offset.set(target);
            scroll_ref.scroll_to_offset(px(target), false);
        }
    });

    BranchPicker {
        ctx,
        state,
        scroll_ref,
    }
}

impl BranchPicker {
    pub(super) fn element(self) -> impl IntoElement {
        let BranchPicker {
            ctx,
            state,
            scroll_ref,
        } = self;
        popover()
            .open(move || Some(state.open.get()))
            .popup_class("transition-opacity duration-150 motion-reduce:duration-0")
            .popup_starting_class("opacity-0")
            .popup_ending_class("opacity-0")
            .on_open_change(move |event: &PopoverEvent| {
                if let PopoverEvent::OpenChange(next, _) = event {
                    state.open.set(*next);
                    if *next {
                        state.query.set(String::new());
                        state.highlight.set(0);
                        state.error.set(None);
                        state.copied.set(false);
                        state.scroll_offset.set(0.0);
                        reload(ctx, state);
                    } else {
                        state.error.set(None);
                    }
                }
            })
            .placement(Placement::Top)
            .align(Align::Start)
            .offset(Points(8.0))
            .margin(Points(8.0))
            .test_id("composer-branch-popover")
            .trigger(branch_trigger(state.git, state.open))
            .child(branch_panel(ctx, state, scroll_ref))
    }
}

fn branch_trigger(git: Signal<Option<GitCheckout>>, open: Signal<bool>) -> impl IntoElement {
    let hovered = signal(false);
    let pressed = signal(false);
    let trigger_color = move || status_chip_color(open.get(), hovered.get(), pressed.get());
    button()
        .test_id("composer-git-branch")
        .accessibility_label(move || {
            let name = branch_name(git);
            Some(SharedString::from(if chinese() {
                format!("Git 分支 {name}，切换分支")
            } else {
                format!("Git branch {name}, switch branch")
            }))
        })
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .px(px(4.0))
        .py(px(2.0))
        .min_h(px(28.0))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| {
            hovered.set(false);
            pressed.set(false);
        })
        .on_press_down(move || pressed.set(true))
        .on_press_up(move || pressed.set(false))
        .child(
            view()
                .flex_none()
                .text_color(trigger_color)
                .transition_colors()
                .child(
                    svg(ImageSrc::svg_markup(GIT_BRANCH_ICON))
                        .flex_none()
                        .w(px(14.0))
                        .h(px(14.0)),
                ),
        )
        .child(
            text(move || branch_name(git))
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(trigger_color)
                .transition_colors()
                .truncate(),
        )
        .child(
            view()
                .flex_none()
                .text_color(trigger_color)
                .transition_colors()
                .child(
                    svg(ImageSrc::svg_markup(CHEVRON_DOWN_ICON))
                        .flex_none()
                        .w(px(10.0))
                        .h(px(10.0)),
                ),
        )
}

fn branch_panel(
    ctx: PickerContext,
    state: PickerSignals,
    scroll_ref: ElementRef,
) -> impl IntoElement {
    view()
        .test_id("branch-panel")
        .w(px(378.0))
        .p_2()
        .flex_col()
        .rounded_2xl()
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.55))
        .bg(move || theme().card)
        .shadow_md()
        .child(
            view()
                .w_full()
                .min_h(px(38.0))
                .px_2()
                .flex_row()
                .items_center()
                .child(
                    text(move || tr("Local branches", "本地分支"))
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(when(
                    move || current_branch(state).is_some(),
                    move || copy_button(state),
                )),
        )
        .child(search_box(ctx, state, scroll_ref))
        .child(when(
            move || blocker_now(ctx, state).is_some(),
            move || {
                banner(
                    "branch-blocker",
                    move || {
                        blocker_now(ctx, state)
                            .map(|blocker| blocker_message(&blocker))
                            .unwrap_or_default()
                    },
                    false,
                )
            },
        ))
        .child(when(
            move || state.pending.get(),
            move || {
                banner(
                    "branch-pending",
                    move || tr("Switching branch…", "正在切换分支…"),
                    false,
                )
            },
        ))
        .child(when(
            move || state.error.get().is_some(),
            move || {
                banner(
                    "branch-error",
                    move || state.error.get().unwrap_or_default(),
                    true,
                )
            },
        ))
        .child(when(
            move || current_branch(state).is_some(),
            move || view().px(px(4.0)).pb(px(2.0)).child(current_row(state)),
        ))
        .child(
            view().px(px(4.0)).child(
                view()
                    .w_full()
                    .h(px(1.0))
                    .bg(move || theme().border.opacity(0.35)),
            ),
        )
        .child(dynamic(move || {
            list_area(ctx, state, scroll_ref).into_element()
        }))
}

fn search_box(
    ctx: PickerContext,
    state: PickerSignals,
    scroll_ref: ElementRef,
) -> impl IntoElement {
    view().w_full().px(px(4.0)).pb(px(4.0)).child(
        view()
            .w_full()
            .h(px(38.0))
            .px_3()
            .flex_row()
            .gap_2()
            .items_center()
            .rounded(px(7.0))
            .border_1()
            .border_color(move || theme().border.opacity(0.45))
            .bg(move || theme().background)
            .focus_within(|s| s.border_color(move || theme().ring))
            .child(control_icon(SEARCH_ICON, 16.0))
            .child(
                input()
                    .test_id("branch-search")
                    .auto_focus(true)
                    .flex_1()
                    .h(px(30.0))
                    .text_sm()
                    .text_color(move || theme().foreground)
                    .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
                    .placeholder(move || tr("Search or create a branch…", "搜索或创建分支…"))
                    .label(move || tr("Search branches", "搜索分支"))
                    .value(move || state.query.get())
                    .submit_behavior(SubmitBehavior::Submit)
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .bg(AdaptiveColor::TRANSPARENT)
                    .on_change(move |text: &str| {
                        state.query.set(text.to_owned());
                        state.highlight.set(0);
                        state.scroll_offset.set(0.0);
                        scroll_ref.scroll_to_offset(px(0.0), false);
                    })
                    .on_submit(move |_: &str| pick_highlighted(ctx, state)),
            ),
    )
}

fn banner(
    test_id: &'static str,
    message: impl Fn() -> String + 'static,
    destructive: bool,
) -> impl IntoElement {
    view().w_full().px(px(4.0)).child(
        view()
            .test_id(test_id)
            .w_full()
            .px(px(8.0))
            .py(px(6.0))
            .mb(px(4.0))
            .rounded(px(6.0))
            .bg(move || theme().foreground.opacity(0.05))
            .child(
                text(message)
                    .w_full()
                    .text_size(px(13.0))
                    .text_color(move || {
                        if destructive {
                            theme().destructive
                        } else {
                            theme().muted_foreground
                        }
                    }),
            ),
    )
}

fn current_row(state: PickerSignals) -> impl IntoElement {
    view()
        .test_id("branch-current")
        .w_full()
        .h(px(BRANCH_ROW_HEIGHT))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .rounded_lg()
        .bg(move || theme().secondary)
        .child(control_icon(GIT_BRANCH_ICON, 16.0))
        .child(
            text(move || current_branch(state).unwrap_or_default())
                .flex_1()
                .min_w(px(0.0))
                .font_family("monospace")
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(
            view()
                .text_color(crate::ui::theme::accent_ink)
                .child(control_icon(CHECK_ICON, 16.0)),
        )
}

fn copy_button(state: PickerSignals) -> impl IntoElement {
    IconButton::new(
        "branch-copy",
        move || {
            if state.copied.get() {
                tr("Branch copied", "分支已复制").to_owned()
            } else {
                tr("Copy branch name", "复制分支名").to_owned()
            }
        },
        view()
            .text_color(move || {
                if state.copied.get() {
                    crate::ui::theme::accent_ink()
                } else {
                    theme().muted_foreground
                }
            })
            .child(
                svg(move || {
                    ImageSrc::svg_markup(if state.copied.get() {
                        CHECK_ICON
                    } else {
                        COPY_ICON
                    })
                })
                .flex_none()
                .w(px(13.0))
                .h(px(13.0)),
            ),
    )
    .size(ControlSize::Sm)
    .tone(IconButtonTone::Default)
    .on_press(move || {
        if let Some(name) = current_branch(state) {
            drop(set_clipboard_text(name));
            state.copied.set(true);
            set_timeout(Duration::from_millis(1200), move || state.copied.set(false));
        }
    })
    .into_element()
}

fn list_area(ctx: PickerContext, state: PickerSignals, scroll_ref: ElementRef) -> AnyElement {
    if state.loading.get() {
        return view()
            .test_id("branch-loading")
            .w_full()
            .px(px(8.0))
            .py(px(10.0))
            .child(
                text(move || tr("Loading branches…", "正在加载分支…"))
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element();
    }
    if let Some(error) = state.load_error.get() {
        return view()
            .test_id("branch-load-error")
            .w_full()
            .px(px(8.0))
            .py(px(8.0))
            .flex_col()
            .gap(px(6.0))
            .child(
                text(load_error_message(&error))
                    .w_full()
                    .text_size(px(13.0))
                    .text_color(move || theme().destructive),
            )
            .child(
                Button::tr("Retry", "重试")
                    .size(ControlSize::Sm)
                    .test_id("branch-retry")
                    .on_press(move || reload(ctx, state))
                    .into_element(),
            )
            .into_element();
    }
    let choices = current_choices(state);
    if choices.options.is_empty() {
        let message = if state.query.get().trim().is_empty() {
            tr("No local branches", "暂无本地分支")
        } else {
            tr("No matching branches", "没有匹配的分支")
        };
        return view()
            .test_id("branch-empty")
            .role(AccessibilityRole::Status)
            .w_full()
            .px(px(8.0))
            .py(px(10.0))
            .child(
                text(message)
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element();
    }
    let disabled = blocker_now(ctx, state).is_some() || state.pending.get();
    let selected = state.highlight.get().min(choices.options.len() - 1);
    let mut list = view()
        .role(AccessibilityRole::Listbox)
        .w_full()
        .flex_col()
        .gap(px(BRANCH_LIST_GAP))
        .p(px(BRANCH_LIST_PADDING));
    for (index, row) in choices.options.into_iter().enumerate() {
        let is_selected = index == selected;
        list = list.child(option_row(ctx, state, row, index, is_selected, disabled));
    }
    scroll()
        .element_ref(&scroll_ref)
        .w_full()
        .max_h(move || {
            px((window().height.0 * 0.38).clamp(BRANCH_ROW_HEIGHT * 3.0, BRANCH_LIST_MAX_HEIGHT))
        })
        .on_scroll(move |event: &ScrollEvent| {
            state.scroll_offset.set(event.offset.y.0);
        })
        .child(list)
        .into_element()
}

fn option_row(
    ctx: PickerContext,
    state: PickerSignals,
    row: BranchRow,
    index: usize,
    selected: bool,
    disabled: bool,
) -> impl IntoElement {
    let current = current_branch(state).unwrap_or_else(|| "HEAD".to_owned());
    let label = option_label(&row, &current);
    let label_for_accessibility = label.clone();
    let test_id = match &row {
        BranchRow::Create(_) => "branch-create".to_owned(),
        BranchRow::Local(_) => format!("branch-option-{index}"),
    };
    let glyph = if matches!(row, BranchRow::Create(_)) {
        PLUS_ICON
    } else {
        GIT_BRANCH_ICON
    };
    let row_for_press = row;
    RowButton::new(move || label_for_accessibility.clone())
        .test_id(test_id)
        .size(ControlSize::Md)
        .selected(move || selected)
        .dimmed(move || disabled)
        .on_mouse_move(move |_event: &MouseEvent| {
            if state.highlight.get_untracked() != index {
                state.highlight.set(index);
            }
        })
        .on_press(move || activate_option(ctx, state, row_for_press.clone()))
        .child(control_icon(glyph, 16.0))
        .child(
            text(label)
                .flex_1()
                .min_w(px(0.0))
                .font_family("monospace")
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .into_element()
}

fn branch_name(git: Signal<Option<GitCheckout>>) -> String {
    match git.get() {
        Some(GitCheckout::Branch(name)) => name,
        _ => String::new(),
    }
}

fn current_branch(state: PickerSignals) -> Option<String> {
    match state.git.get() {
        Some(GitCheckout::Branch(name)) => Some(name),
        _ => None,
    }
}

fn current_choices(state: PickerSignals) -> BranchChoices {
    let current = current_branch(state);
    branch_choices(
        &state.branches.get(),
        current.as_deref(),
        &state.query.get(),
    )
}

fn selectable_options(state: PickerSignals) -> Vec<BranchRow> {
    if state.loading.get() || state.load_error.get().is_some() {
        return Vec::new();
    }
    current_choices(state).options
}

fn blocker_now(ctx: PickerContext, state: PickerSignals) -> Option<BranchBlocker> {
    if ctx.store.workspace_has_running_agent(ctx.workspace) {
        return Some(BranchBlocker::AgentRunning);
    }
    let status = state.status.get()?;
    if let Some(operation) = status.operation {
        return Some(BranchBlocker::Operation(operation));
    }
    if status.dirty_files > 0 {
        return Some(BranchBlocker::Dirty(status.dirty_files));
    }
    None
}

fn pick_highlighted(ctx: PickerContext, state: PickerSignals) {
    let options = selectable_options(state);
    if options.is_empty() {
        return;
    }
    let index = state.highlight.get_untracked().min(options.len() - 1);
    activate_option(ctx, state, options[index].clone());
}

fn activate_option(ctx: PickerContext, state: PickerSignals, row: BranchRow) {
    if state.pending.get_untracked() || blocker_now(ctx, state).is_some() {
        return;
    }
    let target = match &row {
        BranchRow::Local(name) => BranchTarget::Existing(name.clone()),
        BranchRow::Create(name) => BranchTarget::Create(name.clone()),
    };
    state.pending.set(true);
    state.error.set(None);
    let store = ctx.store;
    let workspace_id = ctx.workspace.id;
    ctx.owner.run(|| {
        spawn(async move {
            let result = match store
                .call_method(
                    "switch_branch",
                    json!({ "workspace": workspace_id, "target": target }),
                )
                .await
            {
                Ok(value) => parse_switch_result(value),
                Err(error) => Err(BranchSwitchError::Failed(error)),
            };
            finish_switch(ctx, state, result);
        });
    });
}

fn parse_switch_result(value: Value) -> Result<(), BranchSwitchError> {
    if value.is_null() {
        Ok(())
    } else {
        match serde_json::from_value::<BranchSwitchError>(value) {
            Ok(error) => Err(error),
            Err(error) => Err(BranchSwitchError::Failed(error.to_string())),
        }
    }
}

fn parse_environment_result(value: Value) -> Result<BranchEnvironment, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

fn finish_switch(ctx: PickerContext, state: PickerSignals, result: Result<(), BranchSwitchError>) {
    state.pending.set(false);
    match result {
        Ok(()) => {
            state.open.set(false);
            state.query.set(String::new());
            state.error.set(None);
        }
        Err(BranchSwitchError::AlreadyCurrent) => {
            state.open.set(false);
        }
        Err(BranchSwitchError::Blocked(blocker)) => match blocker {
            BranchBlocker::Operation(operation) => {
                state.load_error.set(None);
                state.status.set(Some(WorktreeStatus {
                    dirty_files: 0,
                    operation: Some(operation),
                }));
            }
            BranchBlocker::Dirty(count) => {
                state.load_error.set(None);
                state.status.set(Some(WorktreeStatus {
                    dirty_files: count,
                    operation: None,
                }));
            }
            BranchBlocker::AgentRunning => {}
            BranchBlocker::Unavailable(_) => reload(ctx, state),
        },
        Err(error) => {
            state.error.set(Some(switch_error_message(&error)));
            reload(ctx, state);
        }
    }
}

fn reload(ctx: PickerContext, state: PickerSignals) {
    state.load_generation.update(|generation| *generation += 1);
    let generation = state.load_generation.get_untracked();
    state.loading.set(true);
    state.load_error.set(None);
    let store = ctx.store;
    let workspace_id = ctx.workspace.id;
    ctx.owner.run(|| {
        spawn(async move {
            let result = store
                .call_method(
                    "load_branch_environment",
                    json!({ "workspace": workspace_id }),
                )
                .await
                .and_then(parse_environment_result);
            if state.load_generation.get_untracked() != generation {
                return;
            }
            state.loading.set(false);
            match result {
                Ok(environment) => {
                    state.branches.set(environment.branches);
                    state.status.set(Some(environment.status));
                    state.load_error.set(None);
                }
                Err(error) => {
                    state.branches.set(Vec::new());
                    state.status.set(None);
                    state.load_error.set(Some(error));
                }
            }
        });
    });
}

fn option_label(row: &BranchRow, current: &str) -> String {
    match row {
        BranchRow::Local(name) => name.clone(),
        BranchRow::Create(name) => {
            if chinese() {
                format!("从 {current} 创建分支 {name}")
            } else {
                format!("Create branch {name} from {current}")
            }
        }
    }
}

fn load_error_message(error: &str) -> String {
    if chinese() {
        format!("无法读取分支：{error}")
    } else {
        format!("Couldn't read branches: {error}")
    }
}

fn switch_error_message(error: &BranchSwitchError) -> String {
    match error {
        BranchSwitchError::InvalidName => tr("That isn't a valid branch name.", "分支名无效。"),
        BranchSwitchError::Failed(detail) => {
            if chinese() {
                format!("切换分支失败：{detail}")
            } else {
                format!("Couldn't switch branches: {detail}")
            }
        }
        BranchSwitchError::Blocked(blocker) => blocker_message(blocker),
        BranchSwitchError::AlreadyCurrent => String::new(),
    }
}

fn blocker_message(blocker: &BranchBlocker) -> String {
    match blocker {
        BranchBlocker::AgentRunning => {
            tr("Wait for the agent to finish.", "等待智能体完成当前任务。")
        }
        BranchBlocker::Operation(operation) => {
            let label = operation_label(*operation);
            if chinese() {
                format!("请先完成或中止进行中的{label}，再切换分支。")
            } else {
                format!("Finish or abort the {label} in progress before switching branches.")
            }
        }
        BranchBlocker::Dirty(count) => {
            if chinese() {
                format!("请先提交或丢弃 {count} 个已更改文件再切换分支。")
            } else if *count == 1 {
                "Commit or discard 1 changed file before switching branches.".to_owned()
            } else {
                format!("Commit or discard {count} changed files before switching branches.")
            }
        }
        BranchBlocker::Unavailable(error) => load_error_message(error),
    }
}

fn operation_label(operation: GitOperation) -> String {
    match operation {
        GitOperation::Merge => tr("merge", "合并"),
        GitOperation::Rebase => tr("rebase", "变基"),
        GitOperation::CherryPick => tr("cherry-pick", "拣选"),
        GitOperation::Revert => tr("revert", "还原"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::is_valid_branch_name;

    #[test]
    fn switch_result_decodes_daemon_json_contract() {
        assert_eq!(parse_switch_result(Value::Null), Ok(()));
        for error in [
            BranchSwitchError::AlreadyCurrent,
            BranchSwitchError::InvalidName,
            BranchSwitchError::Blocked(BranchBlocker::Dirty(2)),
            BranchSwitchError::Blocked(BranchBlocker::Operation(GitOperation::Merge)),
            BranchSwitchError::Failed("fatal: checkout failed".to_owned()),
        ] {
            let value = serde_json::to_value(&error).unwrap();
            assert_eq!(parse_switch_result(value), Err(error));
        }
    }

    #[test]
    fn environment_result_and_filter_helpers_share_daemon_rules() {
        let environment = BranchEnvironment {
            branches: vec!["main".to_owned(), "feature/a".to_owned()],
            status: WorktreeStatus {
                dirty_files: 0,
                operation: None,
            },
        };
        let value = serde_json::to_value(&environment).unwrap();
        assert_eq!(parse_environment_result(value), Ok(environment));

        assert!(is_valid_branch_name("feature/b"));
        assert!(!is_valid_branch_name("bad name"));
        let choices = branch_choices(
            &["main".to_owned(), "feature/a".to_owned()],
            Some("main"),
            "feature/a",
        );
        assert_eq!(choices.current.as_deref(), Some("main"));
        assert_eq!(
            choices.options,
            vec![BranchRow::Local("feature/a".to_owned())]
        );
    }
}
