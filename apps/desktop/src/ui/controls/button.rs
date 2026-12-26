//! App buttons built on `nsh/base`'s buttons.

use std::rc::Rc;

use nsh_base::button;
use nsh_base::theme;
use nsh_core::prelude::*;

use super::tokens::{
    BUTTON_ACTIVE_OPACITY, BUTTON_DISABLED_OPACITY, BUTTON_HOVER_OPACITY, ICON_ACTIVE_OPACITY,
    ICON_DISABLED_OPACITY, ICON_HOVER_ALPHA, RADIUS_LG, RADIUS_SM, SIDEBAR_HOVER_ALPHA,
    SIDEBAR_SELECTED_ALPHA, SURFACE_HOVER_ALPHA, SURFACE_HOVER_ALPHA_STRONG,
};
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ControlSize {
    Xs,
    Sm,
    Md,
    Lg,
}

impl ControlSize {
    pub(crate) const fn button_height(self) -> f32 {
        match self {
            ControlSize::Xs => 24.0,
            ControlSize::Sm => 28.0,
            ControlSize::Md => 32.0,
            ControlSize::Lg => 36.0,
        }
    }

    pub(crate) const fn button_padding_x(self) -> f32 {
        match self {
            ControlSize::Xs => 8.0,
            ControlSize::Sm => 10.0,
            ControlSize::Md => 12.0,
            ControlSize::Lg => 16.0,
        }
    }

    pub(crate) const fn radius(self) -> f32 {
        match self {
            ControlSize::Xs | ControlSize::Sm | ControlSize::Md => RADIUS_SM,
            ControlSize::Lg => RADIUS_LG,
        }
    }

    pub(crate) const fn font_size(self) -> f32 {
        match self {
            ControlSize::Xs => 11.0,
            ControlSize::Sm => 12.0,
            ControlSize::Md => 12.5,
            ControlSize::Lg => 13.0,
        }
    }

    pub(crate) const fn font_weight(self) -> FontWeight {
        match self {
            ControlSize::Lg => FontWeight::SEMIBOLD,
            _ => FontWeight::MEDIUM,
        }
    }

    pub(crate) const fn icon_side(self) -> f32 {
        match self {
            ControlSize::Xs => 20.0,
            ControlSize::Sm => 24.0,
            ControlSize::Md => 28.0,
            ControlSize::Lg => 34.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonTone {
    Primary,
    Secondary,
    Outline,
    Danger,
    Ghost,
}

type LabelFn = Rc<dyn Fn() -> String>;
type ToneFn = Rc<dyn Fn() -> ButtonTone>;
type BoolFn = Rc<dyn Fn() -> bool>;
type ActionFn = Rc<dyn Fn()>;

pub(crate) struct Button {
    label: LabelFn,
    accessibility: Option<LabelFn>,
    test_id: Option<String>,
    tone: ToneFn,
    size: ControlSize,
    disabled: Option<BoolFn>,
    on_press: Option<ActionFn>,
}

impl Button {
    pub(crate) fn new(label: impl Fn() -> String + 'static) -> Self {
        Self {
            label: Rc::new(label),
            accessibility: None,
            test_id: None,
            tone: Rc::new(|| ButtonTone::Secondary),
            size: ControlSize::Md,
            disabled: None,
            on_press: None,
        }
    }

    pub(crate) fn tr(label_en: &'static str, label_zh: &'static str) -> Self {
        Self::new(move || tr(label_en, label_zh).to_owned())
    }

    pub(crate) fn tone(mut self, tone: ButtonTone) -> Self {
        self.tone = Rc::new(move || tone);
        self
    }

    pub(crate) fn tone_fn(mut self, tone: impl Fn() -> ButtonTone + 'static) -> Self {
        self.tone = Rc::new(tone);
        self
    }

    pub(crate) fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn test_id(mut self, test_id: impl Into<String>) -> Self {
        self.test_id = Some(test_id.into());
        self
    }

    pub(crate) fn accessibility_label(mut self, label: impl Fn() -> String + 'static) -> Self {
        self.accessibility = Some(Rc::new(label));
        self
    }

    pub(crate) fn disabled(mut self, disabled: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(disabled));
        self
    }

    pub(crate) fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    pub(crate) fn into_element(self) -> impl IntoElement {
        let label = self.label;
        let accessibility = self.accessibility.unwrap_or_else(|| label.clone());
        let disabled = self.disabled.unwrap_or_else(|| Rc::new(|| false));
        let on_press = self.on_press.unwrap_or_else(|| Rc::new(|| {}));
        let size = self.size;
        let height = size.button_height();
        let padding_x = size.button_padding_x();
        let radius = size.radius();
        let font_size = size.font_size();
        let font_weight = size.font_weight();

        let opacity_disabled = disabled.clone();
        let disabled_prop = disabled.clone();
        let bg_tone = self.tone.clone();
        let hover_tone = self.tone.clone();
        let hover_disabled_bg = disabled.clone();
        let hover_opacity_disabled = disabled.clone();
        let hover_opacity_tone = self.tone.clone();
        let border_tone = self.tone.clone();
        let text_tone = self.tone;
        let mut element = button()
            .accessibility_label(move || Some(SharedString::from(accessibility())))
            .disabled(move || disabled_prop())
            .h(px(height))
            .px(px(padding_x))
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || match border_tone() {
                ButtonTone::Outline => theme().input.opacity(0.7),
                _ => AdaptiveColor::TRANSPARENT,
            })
            .bg(move || match bg_tone() {
                ButtonTone::Primary => theme().primary,
                ButtonTone::Secondary => theme().foreground.opacity(SURFACE_HOVER_ALPHA),
                ButtonTone::Outline => theme().card,
                ButtonTone::Danger => super::super::theme::token_color("danger-bg", theme().muted),
                ButtonTone::Ghost => AdaptiveColor::TRANSPARENT,
            })
            .hover(move |s| {
                s.bg(move || match hover_tone() {
                    ButtonTone::Primary => theme().primary,
                    ButtonTone::Secondary => theme().foreground.opacity(if hover_disabled_bg() {
                        SURFACE_HOVER_ALPHA
                    } else {
                        SURFACE_HOVER_ALPHA_STRONG
                    }),
                    ButtonTone::Outline => theme().muted,
                    ButtonTone::Danger => theme().destructive.opacity(0.18),
                    ButtonTone::Ghost => {
                        if hover_disabled_bg() {
                            AdaptiveColor::TRANSPARENT
                        } else {
                            theme().foreground.opacity(SURFACE_HOVER_ALPHA)
                        }
                    }
                })
                .opacity(move || {
                    if hover_opacity_disabled() {
                        BUTTON_DISABLED_OPACITY
                    } else if matches!(hover_opacity_tone(), ButtonTone::Primary) {
                        BUTTON_HOVER_OPACITY
                    } else {
                        1.0
                    }
                })
            })
            .opacity(move || {
                if opacity_disabled() {
                    BUTTON_DISABLED_OPACITY
                } else {
                    1.0
                }
            })
            .transition_colors()
            .active(|s| s.opacity(BUTTON_ACTIVE_OPACITY))
            .cursor_pointer()
            .on_press(move || on_press())
            .text_color(move || match text_tone() {
                ButtonTone::Primary => theme().primary_foreground,
                ButtonTone::Secondary => theme().foreground,
                ButtonTone::Outline => theme().foreground,
                ButtonTone::Danger => {
                    super::super::theme::token_color("danger-ink", theme().destructive)
                }
                ButtonTone::Ghost => theme().muted_foreground,
            })
            .child(
                text(move || label())
                    .text_size(px(font_size))
                    .font_weight(font_weight),
            );
        if let Some(test_id) = self.test_id {
            element = element.test_id(&test_id);
        }
        element
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum IconButtonTone {
    Default,
    Sidebar,
    OnMedia,
    Primary,
}

pub(crate) struct IconButton {
    test_id: String,
    label: LabelFn,
    icon: AnyElement,
    size: ControlSize,
    tone: IconButtonTone,
    selected: Option<BoolFn>,
    expanded: Option<BoolFn>,
    disabled: Option<BoolFn>,
    on_press: Option<ActionFn>,
    reveal_on_group_hover: bool,
}

impl IconButton {
    pub(crate) fn new(
        test_id: impl Into<String>,
        label: impl Fn() -> String + 'static,
        icon: impl IntoElement,
    ) -> Self {
        Self {
            test_id: test_id.into(),
            label: Rc::new(label),
            icon: icon.into_element(),
            size: ControlSize::Md,
            tone: IconButtonTone::Default,
            selected: None,
            expanded: None,
            disabled: None,
            on_press: None,
            reveal_on_group_hover: false,
        }
    }

    pub(crate) fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn tone(mut self, tone: IconButtonTone) -> Self {
        self.tone = tone;
        self
    }

    pub(crate) fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Some(Rc::new(selected));
        self
    }

    pub(crate) fn expanded(mut self, expanded: impl Fn() -> bool + 'static) -> Self {
        self.expanded = Some(Rc::new(expanded));
        self
    }

    pub(crate) fn disabled(mut self, disabled: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(disabled));
        self
    }

    pub(crate) fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    pub(crate) fn group_reveal(mut self) -> Self {
        self.reveal_on_group_hover = true;
        self
    }

    pub(crate) fn into_element(self) -> impl IntoElement {
        let side = self.size.icon_side();
        let radius = self.size.radius();
        let tone = self.tone;
        let label = self.label;
        let selected = self.selected.unwrap_or_else(|| Rc::new(|| false));
        let disabled = self.disabled.unwrap_or_else(|| Rc::new(|| false));
        let reveal = self.reveal_on_group_hover;

        let base_bg_selected = selected.clone();
        let selected_prop = selected.clone();
        let bg_disabled = disabled.clone();
        let hover_disabled = disabled.clone();
        let hover_selected = selected.clone();
        let opacity_disabled = disabled.clone();
        let disabled_prop = disabled.clone();
        let opacity = move || {
            if opacity_disabled() {
                match tone {
                    IconButtonTone::Primary => BUTTON_DISABLED_OPACITY,
                    _ => ICON_DISABLED_OPACITY,
                }
            } else if reveal {
                0.0
            } else {
                1.0
            }
        };
        let test_id = self.test_id;
        let mut element = button()
            .accessibility_label(move || Some(SharedString::from(label())))
            .selected(move || selected_prop())
            .disabled(move || disabled_prop())
            .w(px(side))
            .h(px(side))
            .rounded(px(radius))
            .border_curve(BorderCurve::Continuous)
            .flex_row()
            .items_center()
            .justify_center()
            .bg(move || match tone {
                IconButtonTone::Primary => {
                    if bg_disabled() {
                        theme().foreground.opacity(0.07)
                    } else {
                        theme().primary
                    }
                }
                IconButtonTone::Default | IconButtonTone::Sidebar | IconButtonTone::OnMedia => {
                    if base_bg_selected() {
                        match tone {
                            IconButtonTone::Sidebar => super::super::theme::token_color(
                                "rail-surface",
                                super::super::theme::rail_foreground()
                                    .opacity(SIDEBAR_SELECTED_ALPHA),
                            ),
                            IconButtonTone::OnMedia => {
                                AdaptiveColor::rgb(0xffffff, 0xffffff).opacity(0.16)
                            }
                            _ => theme().foreground.opacity(SURFACE_HOVER_ALPHA_STRONG),
                        }
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                }
            })
            .hover(move |s| match tone {
                IconButtonTone::Primary => s.opacity(move || {
                    if hover_disabled() {
                        BUTTON_DISABLED_OPACITY
                    } else {
                        BUTTON_HOVER_OPACITY
                    }
                }),
                IconButtonTone::Default => s.bg(move || {
                    if hover_disabled() {
                        if hover_selected() {
                            theme().foreground.opacity(SURFACE_HOVER_ALPHA_STRONG)
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    } else {
                        theme().foreground.opacity(ICON_HOVER_ALPHA)
                    }
                }),
                IconButtonTone::Sidebar => s.bg(move || {
                    if hover_disabled() {
                        if hover_selected() {
                            super::super::theme::rail_foreground().opacity(SIDEBAR_SELECTED_ALPHA)
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    } else if hover_selected() {
                        super::super::theme::rail_foreground().opacity(SIDEBAR_SELECTED_ALPHA)
                    } else {
                        super::super::theme::rail_foreground().opacity(SIDEBAR_HOVER_ALPHA)
                    }
                }),
                IconButtonTone::OnMedia => s.bg(move || {
                    if hover_disabled() {
                        if hover_selected() {
                            AdaptiveColor::rgb(0xffffff, 0xffffff).opacity(0.16)
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    } else {
                        AdaptiveColor::rgb(0xffffff, 0xffffff).opacity(0.12)
                    }
                }),
            })
            .opacity(opacity)
            .transition_colors()
            .active(move |s| {
                s.opacity(match tone {
                    IconButtonTone::Primary => BUTTON_ACTIVE_OPACITY,
                    _ => ICON_ACTIVE_OPACITY,
                })
            })
            .cursor_pointer()
            .text_color(move || match tone {
                IconButtonTone::Primary => {
                    if disabled() {
                        theme().muted_foreground
                    } else {
                        theme().primary_foreground
                    }
                }
                IconButtonTone::Default => theme().muted_foreground,
                IconButtonTone::Sidebar => super::super::theme::rail_muted(),
                IconButtonTone::OnMedia => AdaptiveColor::rgb(0xffffff, 0xffffff),
            })
            .child(self.icon);
        if !test_id.is_empty() {
            element = element.test_id(&test_id);
        }
        if reveal {
            element = element
                .group_hover(|s| s.opacity(1.0))
                .group_focus_within(|s| s.opacity(1.0))
                .transition_opacity();
        }
        if let Some(on_press) = self.on_press {
            element = element.on_press(move || on_press());
        }
        if let Some(expanded) = self.expanded {
            element.expanded(move || Some(expanded()))
        } else {
            element
        }
    }
}
