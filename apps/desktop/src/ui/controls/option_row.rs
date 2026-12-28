//! Selectable option row for selects, popovers and menus.

use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::tokens::{BUTTON_ACTIVE_OPACITY, RADIUS_SM, SURFACE_HOVER_ALPHA};

/// A reusable option row for selects, popovers and menus. Selected and
/// pressable rows adapt their own visuals; the caller only supplies content
/// and state.
pub(crate) struct OptionRow {
    test_id: String,
    title: String,
    selected: Rc<dyn Fn() -> bool>,
    leading: Option<AnyElement>,
    description: Option<String>,
    badge: Option<(Option<String>, String)>,
    title_color: Option<Rc<dyn Fn() -> AdaptiveColor>>,
    trailing: Option<Rc<dyn Fn() -> Option<AnyElement>>>,
    on_press: Option<Rc<dyn Fn()>>,
}

impl OptionRow {
    pub(crate) fn new(test_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            test_id: test_id.into(),
            title: title.into(),
            selected: Rc::new(|| false),
            leading: None,
            description: None,
            badge: None,
            title_color: None,
            trailing: None,
            on_press: None,
        }
    }

    pub(crate) fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Rc::new(selected);
        self
    }

    pub(crate) fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_element());
        self
    }

    pub(crate) fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub(crate) fn badge_with_test_id(
        mut self,
        test_id: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        self.badge = Some((Some(test_id.into()), text.into()));
        self
    }

    pub(crate) fn title_color(mut self, color: impl Fn() -> AdaptiveColor + 'static) -> Self {
        self.title_color = Some(Rc::new(color));
        self
    }

    /// Optional trailing content rendered before the check mark while the
    /// builder returns `Some`; returning `None` hides it without reserving room.
    pub(crate) fn trailing(mut self, trailing: impl Fn() -> Option<AnyElement> + 'static) -> Self {
        self.trailing = Some(Rc::new(trailing));
        self
    }

    pub(crate) fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    pub(crate) fn into_element(self) -> AnyElement {
        let selected = self.selected;
        let selected_bg = selected.clone();
        let selected_check = selected.clone();
        let title = self.title;
        let title_color = self
            .title_color
            .unwrap_or_else(|| Rc::new(|| theme().foreground));
        // NSH Select renders items through render_item; a nested button would
        // swallow the item press, so selectable rows stay pressable views.
        let mut row = view()
            .test_id(&self.test_id)
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(8.0))
            .py(px(8.0))
            .rounded(px(RADIUS_SM))
            .bg(move || {
                if selected_bg() {
                    theme().accent
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(move |s| {
                s.bg(move || {
                    if selected() {
                        theme().accent
                    } else {
                        theme().foreground.opacity(SURFACE_HOVER_ALPHA)
                    }
                })
            })
            .transition_colors()
            .duration(super::feedback_ms)
            .active(|s| s.opacity(BUTTON_ACTIVE_OPACITY));
        if let Some(on_press) = self.on_press {
            let state = selected_check.clone();
            let label = title.clone();
            row = row
                .role(AccessibilityRole::Button)
                .label(move || label.clone())
                .accessibility_state(move || AccessibilityState {
                    selected: state(),
                    ..Default::default()
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .on_press(move || on_press());
        }
        if let Some(leading) = self.leading {
            row = row.child(leading);
        }
        let mut heading = view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                text(move || title.clone())
                    .min_w(px(0.0))
                    .flex_shrink(1.0)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || title_color())
                    .truncate(),
            );
        if let Some((badge_test_id, badge_text)) = self.badge {
            let mut badge = view()
                .flex_none()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(move || theme().foreground.opacity(0.06))
                .child(
                    text(move || badge_text.clone())
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                );
            if let Some(test_id) = badge_test_id {
                badge = badge.test_id(&test_id);
            }
            heading = heading.child(badge);
        }
        let mut content = view()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap(px(1.0))
            .child(heading);
        if let Some(description) = self.description {
            content = content.child(
                text(move || description.clone())
                    .w_full()
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
            );
        }
        row = row.child(content);
        if let Some(trailing) = self.trailing {
            let condition = trailing.clone();
            row = row.child(when(
                move || condition().is_some(),
                move || trailing().unwrap_or_else(|| view().into_element()),
            ));
        }
        row.child(
            view()
                .flex_none()
                .opacity(move || if selected_check() { 1.0_f32 } else { 0.0 })
                .text_color(crate::ui::theme::accent_ink)
                .child(super::control_icon(super::CHECK_ICON, 16.0)),
        )
        .into_element()
    }
}
