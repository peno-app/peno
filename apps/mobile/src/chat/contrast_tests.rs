//! WCAG contrast audit for internal `Chat` screens and state branches
//! (online session list, empty states, verify code, conversation, approvals).

use super::*;
use nsh_engine::{ColorScheme, EngineConfig};
use nsh_testing::Headless;

fn luma(channel: u32) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn blend(fg: u32, bg: u32, alpha: f64) -> u32 {
    let mix = |f: u32, b: u32| {
        (f as f64 * alpha + b as f64 * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u32
    };
    (mix((fg >> 24) & 0xff, (bg >> 24) & 0xff) << 24)
        | (mix((fg >> 16) & 0xff, (bg >> 16) & 0xff) << 16)
        | (mix((fg >> 8) & 0xff, (bg >> 8) & 0xff) << 8)
        | 0xff
}

fn contrast(fg: u32, bg: u32) -> f64 {
    let l1 = 0.2126 * luma((fg >> 24) & 0xff)
        + 0.7152 * luma((fg >> 16) & 0xff)
        + 0.0722 * luma((fg >> 8) & 0xff);
    let l2 = 0.2126 * luma((bg >> 24) & 0xff)
        + 0.7152 * luma((bg >> 16) & 0xff)
        + 0.0722 * luma((bg >> 8) & 0xff);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn audit(app: &Headless, scheme: ColorScheme, label: &str) {
    let screen = app.screen();
    let nodes = screen.layout_nodes();
    let base_bg = if matches!(scheme, ColorScheme::Dark) {
        PAPER.dark
    } else {
        PAPER.light
    };
    let base_bg = u32::from(base_bg.to_rgb());
    let mut problems = Vec::new();
    let mut texts: Vec<String> = screen
        .texts()
        .into_iter()
        .map(str::trim)
        .filter(|t| t.chars().count() >= 2 && !t.contains('\u{fffc}'))
        .map(str::to_owned)
        .collect();
    texts.sort();
    texts.dedup();
    let mut checked = 0;
    for text in &texts {
        let sel = format!("text:{text}");
        if screen.count(&sel).unwrap_or(0) != 1 {
            continue;
        }
        let Ok(Some(layout)) = screen.layout(&sel) else {
            continue;
        };
        if layout.hidden || layout.clipped || layout.bounds.size.width.0 <= 0.0 {
            continue;
        }
        let Ok(style) = screen.span_style(&sel) else {
            continue;
        };
        checked += 1;
        let fg = style.color.0;
        let cx = layout.bounds.origin.x.0 + layout.bounds.size.width.0 / 2.0;
        let cy = layout.bounds.origin.y.0 + layout.bounds.size.height.0 / 2.0;
        let mut candidates: Vec<_> = nodes
            .iter()
            .filter(|n| {
                !n.hidden
                    && cx >= n.bounds.origin.x.0 - 0.5
                    && cx <= n.bounds.origin.x.0 + n.bounds.size.width.0 + 0.5
                    && cy >= n.bounds.origin.y.0 - 1.0
                    && cy <= n.bounds.origin.y.0 + n.bounds.size.height.0 + 1.0
            })
            .collect();
        candidates.sort_by(|a, b| {
            (a.bounds.size.width.0 * a.bounds.size.height.0)
                .partial_cmp(&(b.bounds.size.width.0 * b.bounds.size.height.0))
                .unwrap()
        });
        let mut bg = base_bg;
        for cand in candidates {
            if let Ok(Some(vs)) = screen.view_style(&format!("view:{}", cand.id))
                && let Some(c) = vs.background_color
            {
                let a = ((c & 0xff) as f64 / 255.0) * vs.effective_opacity.min(1.0) as f64;
                bg = blend(c, bg, a);
                if a >= 0.9 {
                    break;
                }
            }
        }
        let ratio = contrast(fg, bg);
        if ratio < 4.5 {
            problems.push(format!(
                "`{text}` fg=#{fg:08x} bg=#{bg:08x} size={:.1} ratio={ratio:.2}",
                style.font_size.0
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "[{label}] checked {checked} text nodes, {} low-contrast (<4.5):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

fn build_ui(
    phase: Phase,
    empty: bool,
    approval: bool,
    open_conversation: bool,
) -> impl IntoElement {
    let routes = signal(if open_conversation {
        vec![Route::Home, Route::Conversation(7)]
    } else {
        vec![Route::Home]
    });
    let chat = Chat::new(routes);
    chat.phase.set(phase.clone());
    chat.workspace.set("MacBook Pro".into());
    chat.agents.set(vec![AgentOption {
        id: "claude".into(),
        name: "Claude".into(),
    }]);
    chat.agent.set(Some("Claude".into()));
    if matches!(phase, Phase::Verify(_)) {
        let (tx, _rx) = oneshot::channel();
        chat.approval.replace(Some(tx));
    }
    chat.workspaces.set(vec![probe::app::Workspace {
        id: 1,
        name: "native-agent-ide".into(),
        icon: None,
        sessions: if empty {
            vec![]
        } else {
            vec![
                Session {
                    id: 7,
                    title: "优化移动端列表性能".into(),
                    agent: "Claude".into(),
                    agent_id: Some("claude".into()),
                    last_message: Some("正在重构 List 虚拟滚动".into()),
                    status: Status::Running,
                    writable: true,
                    pinned: false,
                    draft: false,
                    updated_at_ms: Some(1_700_000_000_000),
                },
                Session {
                    id: 8,
                    title: "修复 relay 断线重连".into(),
                    agent: "Claude".into(),
                    agent_id: Some("claude".into()),
                    last_message: Some("需要执行 cargo test".into()),
                    status: Status::Approval,
                    writable: true,
                    pinned: false,
                    draft: false,
                    updated_at_ms: Some(1_700_000_000_000),
                },
                Session {
                    id: 9,
                    title: "补充握手协议测试".into(),
                    agent: "Claude".into(),
                    agent_id: Some("claude".into()),
                    last_message: Some("全部通过".into()),
                    status: Status::Idle,
                    writable: false,
                    pinned: true,
                    draft: false,
                    updated_at_ms: Some(1_700_000_000_000),
                },
            ]
        },
        truncated: false,
    }]);
    chat.active_workspace.set(1);
    chat.workspace_expanded.set(HashSet::from([1]));

    if open_conversation {
        chat.current.set(Some(Session {
            id: 7,
            title: "优化移动端列表性能".into(),
            agent: "Claude".into(),
            agent_id: Some("claude".into()),
            last_message: None,
            status: if approval {
                Status::Approval
            } else {
                Status::Running
            },
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        if !approval {
            chat.controls.update(|c| {
                c.permission_mode = "full-access".into();
                c.permission_modes = vec!["ask".into(), "full-access".into()];
            });
        }
        chat.messages.set(vec![
            Message::User {
                id: 1,
                text: "帮我优化列表加载速度".into(),
                thumbnails: vec![],
            },
            Message::Assistant {
                id: 2,
                text: "已经定位到虚拟列表的预估行高问题，正在修改代码。".into(),
                streaming: false,
            },
        ]);
        if approval {
            chat.capabilities.update(|c| {
                c.allow_always = true;
                c.approvals = true;
            });
            chat.interaction.set(Some(Interaction::Approval {
                request_id: "r1".into(),
                tool: "Bash".into(),
                summary: "cargo test -p peno-link".into(),
            }));
        }
    }

    view().flex_1().child(
        nav_stack()
            .w_full()
            .flex_1()
            .child(chat.home_page(routes))
            .child(when(
                move || open_conversation,
                move || chat.conversation_page(),
            )),
    )
}

macro_rules! case_component {
    ($name:ident, $phase:expr, $empty:expr, $approval:expr, $conv:expr) => {
        #[component]
        fn $name() -> impl IntoElement {
            build_ui($phase, $empty, $approval, $conv)
        }
    };
}

case_component!(
    VerifyCase,
    Phase::Verify("A1B2 C3D4".into()),
    false,
    false,
    false
);
case_component!(ConnectingCase, Phase::Connecting, false, false, false);
case_component!(OnlineListCase, Phase::Online, false, false, false);
case_component!(OnlineEmptyCase, Phase::Online, true, false, false);
case_component!(ChatNormalCase, Phase::Online, false, false, true);
case_component!(ChatApprovalCase, Phase::Online, false, true, true);

case_component!(ReconnectingCase, Phase::Reconnecting, false, false, false);

#[component]
fn CollapsedWorkspaceCase() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.phase.set(Phase::Online);
    chat.workspaces.set(vec![
        probe::app::Workspace {
            id: 1,
            name: "Studio Project".into(),
            icon: None,
            sessions: vec![],
            truncated: false,
        },
        probe::app::Workspace {
            id: 2,
            name: "Another Workspace".into(),
            icon: None,
            sessions: vec![],
            truncated: false,
        },
    ]);
    chat.active_workspace.set(1);
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
}

#[component]
fn SheetsOpenCase() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.phase.set(Phase::Online);
    chat.controls.set(probe::app::SessionControls {
        model: None,
        models: vec![probe::app::ModelOption {
            id: "sonnet".into(),
            name: "Claude Sonnet".into(),
            provider: None,
            credit_multiplier: None,
        }],
        effort: None,
        effort_options: vec![],
        allow_default_effort: true,
        permission_modes: vec![],
        permission_mode: String::new(),
    });
    chat.capabilities.update(|c| c.controls = true);
    chat.sheet_open.set(true);
    chat.attach_sheet_open.set(true);
    view().flex_1().child(
        nav_stack()
            .w_full()
            .flex_1()
            .child(chat.conversation_page()),
    )
}

fn run_one(root: nsh_core::element::Root, label: &str, scheme: ColorScheme) {
    let mut cfg = EngineConfig::new(root);
    cfg.environment.color_scheme = scheme;
    cfg.environment.reduce_motion = true;
    cfg.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    cfg.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(cfg.environment.locale);
    cfg.viewport = Size::new(px(390.), px(844.));
    let mut app = Headless::start(cfg).unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    audit(&app, scheme, label);
}

#[test]
fn timeline_and_status_tokens_are_legible_in_both_appearances() {
    for (ink, surface) in [
        (GREEN, SUCCESS_BG),
        (RED, DANGER_BG),
        (SUBTLE, PAPER),
        (INK, CODE_BG),
        (INVERSE_AMBER, HERO_DARK),
    ] {
        for (fg, bg) in [(ink.light, surface.light), (ink.dark, surface.dark)] {
            let ratio = contrast(nsh_core::Color::from(fg).0, nsh_core::Color::from(bg).0);
            assert!(ratio >= 4.5, "{fg:?} on {bg:?}: {ratio:.2}:1");
        }
    }
}

#[test]
fn internal_states_meet_45_contrast_in_light_and_dark() {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        run_one(
            nsh_testing::windowed_root::<VerifyCase>(),
            "VerifyCode",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<ConnectingCase>(),
            "Connecting",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<OnlineListCase>(),
            "OnlineList",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<OnlineEmptyCase>(),
            "OnlineEmpty",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<ChatNormalCase>(),
            "ChatNormal",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<ChatApprovalCase>(),
            "ChatApproval",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<ReconnectingCase>(),
            "Reconnecting (saved workspace)",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<CollapsedWorkspaceCase>(),
            "Collapsed workspaces",
            scheme,
        );
        run_one(
            nsh_testing::windowed_root::<SheetsOpenCase>(),
            "Conversation sheets",
            scheme,
        );
    }
}
