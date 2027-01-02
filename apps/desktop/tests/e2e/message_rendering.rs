//! Contrast and alignment checks for message rendering in light and dark modes.
use super::support::*;
use nsh_core::element::px;
use nsh_engine::ColorScheme;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static WARNINGS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
struct WarningCapture;
impl log::Log for WarningCapture {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata())
            && let Some(warnings) = WARNINGS.get()
        {
            warnings.lock().unwrap().push(record.args().to_string());
        }
    }
    fn flush(&self) {}
}
static CAPTURE: WarningCapture = WarningCapture;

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

fn background_of(app: &Headless, sel: &str, base_bg: u32) -> (u32, Option<String>) {
    let screen = app.screen();
    let nodes = screen.layout_nodes();
    let Ok(Some(layout)) = screen.layout(sel) else {
        return (base_bg, None);
    };
    let mut by_id = std::collections::HashMap::new();
    for n in &nodes {
        by_id.insert(n.id, n);
    }
    let text_view = nodes
        .iter()
        .filter(|n| {
            !n.hidden
                && n.text.is_some()
                && layout.bounds.origin.x.0 >= n.bounds.origin.x.0 - 1.0
                && layout.bounds.origin.y.0 >= n.bounds.origin.y.0 - 1.0
                && layout.bounds.origin.x.0 + layout.bounds.size.width.0
                    <= n.bounds.origin.x.0 + n.bounds.size.width.0 + 1.0
                && layout.bounds.origin.y.0 + layout.bounds.size.height.0
                    <= n.bounds.origin.y.0 + n.bounds.size.height.0 + 1.0
        })
        .min_by(|a, b| {
            (a.bounds.size.width.0 * a.bounds.size.height.0)
                .partial_cmp(&(b.bounds.size.width.0 * b.bounds.size.height.0))
                .unwrap()
        });
    let mut candidates = Vec::new();
    let mut cursor = text_view.map(|n| n.id);
    while let Some(id) = cursor {
        if let Some(node) = by_id.get(&id) {
            if !node.hidden {
                candidates.push(*node);
            }
            cursor = Some(node.parent);
        } else {
            break;
        }
    }
    let mut bg = base_bg;
    let mut source = None;
    for cand in candidates {
        if let Ok(Some(vs)) = screen.view_style(&format!("view:{}", cand.id))
            && let Some(c) = vs.background_color
        {
            let a = ((c & 0xff) as f64 / 255.0) * vs.effective_opacity.min(1.0) as f64;
            if a >= 0.5 {
                bg = blend(c, bg, a);
                source = Some(format!("#{c:08x}@{a:.2}"));
            }
            if a >= 0.9 {
                break;
            }
        }
    }
    (bg, source)
}

fn audit_screen(app: &Headless, scheme: ColorScheme, _label: &str) -> Vec<String> {
    let screen = app.screen();
    let base_bg: u32 = if scheme == ColorScheme::Light {
        0xfffefcff
    } else {
        0x232220ff
    };
    let mut texts: Vec<String> = screen
        .texts()
        .into_iter()
        .map(str::trim)
        .filter(|t| t.chars().count() >= 2 && !t.contains('\u{fffc}'))
        .map(str::to_owned)
        .collect();
    texts.sort();
    texts.dedup();
    let mut problems = Vec::new();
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
        let (bg, source) = background_of(app, &sel, base_bg);
        let fg = style.color.0;
        let ratio = contrast(fg, bg);
        if ratio < 4.5 {
            problems.push(format!(
                "`{text}` fg=#{fg:08x} bg=#{bg:08x} ({source:?}) size={:.1} ratio={ratio:.2}",
                style.font_size.0
            ));
        }
    }
    problems
}

fn start_scheme(tag: &str, scheme: ColorScheme) -> (Headless, PathBuf, PathBuf) {
    let mut config = app_config();
    config.environment.color_scheme = scheme;
    config.environment.reduce_motion = true;
    start_app_with_config(tag, Some(nsh_core::platform::Os::MacOs), config)
}

#[test]
fn message_rendering_keeps_contrast_and_60pt_inset_in_light_and_dark() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let label = format!("{scheme:?}");
        let (mut app, _project, _log) = start_scheme("render-contrast", scheme);
        app.wait_for("id:workspace-welcome").unwrap();
        app.press("id:welcome-open-folder").unwrap();
        app.wait_for("id:composer-input").unwrap();

        // A fenced code block in a reply.
        app.type_text(input_selector(), "show codeblock please")
            .unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Here is the code:").unwrap();
        app.wait_for("Idle · $0.001").unwrap();

        // A tool step with both result and JSON input.
        app.type_text(input_selector(), "please write note.txt")
            .unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Created note.txt.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();

        // Expand the single tool step so its charcoal detail panel is visible.
        let group = app
            .screen()
            .layout("id:process-group-5")
            .unwrap()
            .expect("tool process group is laid out")
            .bounds;
        app.press("id:process-group-5").unwrap();
        app.wait_for("id:tool-detail").unwrap();

        // Header, step title, body prose and detail share the 60pt left inset.
        assert_eq!(
            group.size.height,
            px(32.0),
            "{label}: process header height"
        );
        let step_title = app
            .screen()
            .layout("id:tool-step-5")
            .unwrap()
            .expect("single step title is laid out")
            .bounds;
        assert_eq!(
            step_title.origin.x.0 - group.origin.x.0,
            60.0,
            "{label}: process header title inset"
        );
        let tool_detail_text = app
            .screen()
            .layout("text:File created successfully at: /example/project/note.txt")
            .unwrap()
            .expect("tool result is laid out")
            .bounds;
        // 60pt body inset + 12pt panel padding (`px-3`).
        assert_eq!(
            tool_detail_text.origin.x.0 - group.origin.x.0,
            72.0,
            "{label}: tool detail inset"
        );

        // The charcoal tool output panel reads ivory in both modes.
        let result = app
            .screen()
            .span_style("text:File created successfully at: /example/project/note.txt")
            .unwrap()
            .color
            .0;
        assert_eq!(result, 0xfff9efff, "{label}: tool result foreground");

        let problems = audit_screen(&app, scheme, &label);
        assert!(
            problems.is_empty(),
            "[{label}] low contrast text:\n{}",
            problems.join("\n")
        );
    }
}

#[test]
fn tsx_icons_and_add_menu_emit_no_runtime_warnings() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let warnings = WARNINGS.get_or_init(|| Mutex::new(Vec::new()));
    let _ = log::set_logger(&CAPTURE);
    log::set_max_level(log::LevelFilter::Warn);
    warnings.lock().unwrap().clear();

    let (mut app, _project, _log) = start_app("icon-warnings");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Opening a session renders provider marks, the brand signal mark and
    // composer status icons; a message turn renders assistant/tool icons too.
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    // Open, navigate and dismiss the composer add menu so its reactive state
    // transitions run (ComposerAddMenu.tsx).
    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("id:add-menu-search").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:composer-add-panel", std::time::Duration::from_secs(2))
        .unwrap();

    // Provider marks on the Usage page reach `<Icon>` directly.
    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-refresh").unwrap();
    app.press("id:usage-providers").unwrap();
    app.wait_for("id:usage-providers-panel").unwrap();

    let captured = warnings.lock().unwrap().clone();
    let unsupported: Vec<_> = captured
        .iter()
        .filter(|warning| warning.contains("svg: unsupported source"))
        .cloned()
        .collect();
    assert!(
        unsupported.is_empty(),
        "unsupported SVG sources: {unsupported:#?}"
    );
    // TSX reactive effects report `<anonymous> (bundle.js:line:col)`, while
    // unrelated Rust effects report a `.rs:` path.
    let effect_writes: Vec<_> = captured
        .iter()
        .filter(|warning| {
            warning.contains("a signal was written in an effect") && warning.contains("bundle.js:")
        })
        .cloned()
        .collect();
    assert!(
        effect_writes.is_empty(),
        "TSX reactive effect writes: {effect_writes:#?}"
    );
}
