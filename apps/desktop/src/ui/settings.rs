//! The secondary preferences window. The sidebar and form header stay put; only
//! the active pane owns scrollable content, local drafts and transient dialogs.

mod about;
mod agents;
pub(super) use about::app_version;

use nsh_base::{SelectItem, tab, tabs, theme, tooltip};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::{Input, input};
use nsh_core::geometry::Axis;
use nsh_core::platform::Os;
use nsh_core::prelude::*;

use super::controls::{
    Button, ButtonTone, ControlSize, FIELD_HEIGHT, FIELD_RADIUS, IconButton, IconButtonTone,
    OptionRow, SHIELD_ICON, SelectSize, SelectTriggerTone, app_select, control_icon, feedback_ms,
    provider_icon_view, select_trigger, spinning_refresh_icon, switch_control,
};
use super::labels::{effort_label, permission_mode_description, permission_mode_label};
use super::theme as palette;
use crate::agent::events::ModelInfo;
use crate::agent::provider::ProviderKind;
use crate::i18n::{LanguagePreference, tr};
use crate::state::{AgentStatus, SettingsTab, Store, ThemePreference};

pub(super) const CARD_RADIUS: f32 = 16.0;

use super::controls::{CHECK_ICON, CLOSE_ICON};

/// The Agents settings tab (not yet ported to TSX).
#[component]
pub fn AgentsTab() -> impl IntoElement {
    agents::agents_tab(crate::bridge::store())
}

/// The About settings tab (not yet ported to TSX).
#[component]
pub fn AboutTab() -> impl IntoElement {
    about::about_tab(crate::bridge::store())
}

pub(super) fn section_title(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .role(AccessibilityRole::Header)
        .accessibility_level(2)
        .text_base()
        .line_height(px(22.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().foreground)
}

pub(super) fn section_description(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .text_sm()
        .line_height(px(21.0))
        .text_color(move || theme().muted_foreground)
}

fn settings_card(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(CARD_RADIUS))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(palette::surface_subtle)
        .child(content)
}

pub(super) fn field_label(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .text_sm()
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(move || theme().foreground)
}

// The settings action variant adds an optional leading glyph and a stable lane
// for labels that change while a request is in progress.
pub(super) fn action_button(
    test_id: &str,
    label: impl Fn() -> String + Copy + 'static,
    icon: &'static str,
    width: f32,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    nsh_base::button()
        .test_id(test_id)
        .accessibility_label(move || Some(label().into()))
        .on_press(on_press)
        .flex_none()
        .min_w(px(width))
        .min_h(px(34.0))
        .px_3()
        .flex_row()
        .gap(px(7.0))
        .items_center()
        .justify_center()
        .rounded(px(FIELD_RADIUS))
        .border_1()
        .border_color(move || {
            if primary {
                theme().primary
            } else {
                theme().input
            }
        })
        .bg(move || {
            if primary {
                theme().primary
            } else {
                theme().card
            }
        })
        .text_color(move || {
            if primary {
                theme().primary_foreground
            } else {
                theme().foreground
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if primary {
                    theme().primary.opacity(0.9)
                } else {
                    theme().muted
                }
            })
        })
        .active(|s| {
            s.opacity(0.75)
                .scale(move || if reduce_motion() { 1.0_f32 } else { 0.97_f32 })
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.5))
        .transition()
        .duration(feedback_ms)
        .when(!icon.is_empty(), |v| v.child(control_icon(icon, 16.0)))
        .child(
            text(label)
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM),
        )
}

pub(super) fn settings_input(test_id: &str, label: impl Fn() -> String + 'static) -> Input {
    input()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Textbox)
        .label(label)
        .auto_correct(false)
        .auto_capitalize(AutoCapitalize::None)
        .text_size(px(13.0))
        .text_color(move || theme().foreground)
        .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
        .w_full()
        .min_w_0()
        .h(px(FIELD_HEIGHT))
        .px_3()
        .rounded(px(FIELD_RADIUS))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .focus(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
}
