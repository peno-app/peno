//! App-owned interactive row for navigation, menus and option lists.

use std::rc::Rc;

use nsh_base::button;
use nsh_base::theme;
use nsh_core::prelude::*;

use super::button::ControlSize;
use super::tokens::{
    BUTTON_DISABLED_OPACITY, RADIUS_LG, RADIUS_SM, SIDEBAR_HOVER_ALPHA, SIDEBAR_SELECTED_ALPHA,
    SURFACE_HOVER_ALPHA,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowTone {
    Default,
    Sidebar,
}

type LabelFn = Rc<dyn Fn() -> String>;
type BoolFn = Rc<dyn Fn() -> bool>;
type ActionFn = Rc<dyn Fn()>;
type MouseMoveFn = Rc<dyn Fn(&MouseEvent)>;

pub(crate) struct RowButton {
    test_id: Option<String>,
    label: LabelFn,
    tone: RowTone,
    size: ControlSize,
    selected: Option<BoolFn>,
    highlighted: Option<BoolFn>,
    expanded: Option<BoolFn>,
    dimmed: Option<BoolFn>,
    on_press: Option<ActionFn>,
    on_mouse_move: Option<MouseMoveFn>,
    role: Option<AccessibilityRole>,
    children: Vec<AnyElement>,
}

impl RowButton {
    pub(crate) fn new(label: impl Fn() -> String + 'static) -> Self {
        Self {
            test_id: None,
            label: Rc::new(label),
            tone: RowTone::Default,
            size: ControlSize::Md,
            selected: None,
            highlighted: None,
            expanded: None,
            dimmed: None,
            on_press: None,
            on_mouse_move: None,
            role: None,
            children: Vec::new(),
        }
    }

    pub(crate) fn tone(mut self, tone: RowTone) -> Self {
        self.tone = tone;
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

    pub(crate) fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Some(Rc::new(selected));
        self
    }

    pub(crate) fn highlighted(mut self, highlighted: impl Fn() -> bool + 'static) -> Self {
        self.highlighted = Some(Rc::new(highlighted));
        self
    }

    pub(crate) fn expanded(mut self, expanded: impl Fn() -> bool + 'static) -> Self {
        self.expanded = Some(Rc::new(expanded));
        self
    }

    pub(crate) fn dimmed(mut self, dimmed: impl Fn() -> bool + 'static) -> Self {
        self.dimmed = Some(Rc::new(dimmed));
        self
    }

    pub(crate) fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    pub(crate) fn on_mouse_move(mut self, on_mouse_move: impl Fn(&MouseEvent) + 'static) -> Self {
        self.on_mouse_move = Some(Rc::new(on_mouse_move));
        self
    }

    pub(crate) fn role(mut self, role: AccessibilityRole) -> Self {
        self.role = Some(role);
        self
    }

    pub(crate) fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_element());
        self
    }

    pub(crate) fn into_element(mut self) -> impl IntoElement {
        let size = self.size;
        let (height, padding_x) = match size {
            ControlSize::Xs => (24.0, 6.0),
            ControlSize::Sm => (28.0, 8.0),
            ControlSize::Md => (32.0, 8.0),
            ControlSize::Lg => (36.0, 10.0),
        };
        let radius = match size {
            ControlSize::Xs | ControlSize::Sm => 6.0,
            ControlSize::Md => RADIUS_SM,
            ControlSize::Lg => RADIUS_LG,
        };
        let tone = self.tone;
        let label = self.label;
        let selected = self.selected.unwrap_or_else(|| Rc::new(|| false));
        let highlighted = self.highlighted.unwrap_or_else(|| Rc::new(|| false));
        let dimmed = self.dimmed.unwrap_or_else(|| Rc::new(|| false));
        let on_press = self.on_press.unwrap_or_else(|| Rc::new(|| {}));

        let base_selected = selected.clone();
        let selected_prop = selected.clone();
        let base_highlighted = highlighted.clone();
        let hover_selected = selected.clone();
        let hover_highlighted = highlighted.clone();
        let hover_dimmed = dimmed.clone();
        let opacity_dimmed = dimmed;
        let base = button()
            .group()
            .accessibility_label(move || Some(SharedString::from(label())))
            .selected(move || selected_prop())
            .w_full()
            .px(px(padding_x))
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded(px(radius))
            .border_curve(BorderCurve::Continuous);
        let mut element = base.h(px(height));
        element = element
            .bg(move || {
                if base_selected() {
                    match tone {
                        RowTone::Default => theme().accent,
                        RowTone::Sidebar => super::super::theme::token_color(
                            "rail-selected",
                            super::super::theme::rail_foreground().opacity(SIDEBAR_SELECTED_ALPHA),
                        ),
                    }
                } else if base_highlighted() {
                    crate::ui::theme::brand_accent().opacity(0.12)
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(move |s| {
                s.bg(move || {
                    let selected = hover_selected();
                    let highlighted = hover_highlighted();
                    let resting = || {
                        if selected {
                            match tone {
                                RowTone::Default => theme().accent,
                                RowTone::Sidebar => super::super::theme::token_color(
                                    "rail-selected",
                                    super::super::theme::rail_foreground()
                                        .opacity(SIDEBAR_SELECTED_ALPHA),
                                ),
                            }
                        } else if highlighted {
                            crate::ui::theme::brand_accent().opacity(0.12)
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    };
                    if hover_dimmed() || highlighted {
                        return resting();
                    }
                    match tone {
                        RowTone::Default => {
                            if selected {
                                theme().accent
                            } else {
                                theme().foreground.opacity(SURFACE_HOVER_ALPHA)
                            }
                        }
                        RowTone::Sidebar => {
                            if selected {
                                super::super::theme::token_color(
                                    "rail-selected-hover",
                                    theme().sidebar_accent,
                                )
                            } else {
                                super::super::theme::token_color(
                                    "rail-hover",
                                    super::super::theme::rail_foreground()
                                        .opacity(SIDEBAR_HOVER_ALPHA),
                                )
                            }
                        }
                    }
                })
            })
            .opacity(move || {
                if opacity_dimmed() {
                    BUTTON_DISABLED_OPACITY
                } else {
                    1.0
                }
            })
            .transition_colors()
            .active(|s| s.opacity(0.65))
            .cursor_pointer()
            .on_press(move || on_press());
        if let Some(test_id) = self.test_id {
            element = element.test_id(&test_id);
        }
        if let Some(role) = self.role {
            element = element.role(role);
        }
        if let Some(expanded) = self.expanded {
            element = element.expanded(move || Some(expanded()));
        }
        if let Some(on_mouse_move) = self.on_mouse_move {
            element = element.on_mouse_move(move |event: &MouseEvent| on_mouse_move(event));
        }
        for child in self.children.drain(..) {
            element = element.child(child);
        }
        element
    }
}
