//! Lightweight source guard for the `nsh-icon` / Lucide migration.
//!
//! UI icons must come from `nsh-icon` / `nsh-icon-lucide` (TSX `<Icon>`/shared
//! `icons` map, Rust `Lucide::...data_uri()`). Brand marks, illustrations, bot
//! avatars, QR/scan frames and provider marks remain custom artwork, encoded as
//! `data:image/svg+xml` URIs before they reach an NSH renderer. See the icon
//! source-of-truth section in `docs/architecture.md` for the exact boundary.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap()
}

fn ui_sources() -> Vec<PathBuf> {
    let roots = [
        "apps/desktop/app",
        "apps/desktop/src",
        "apps/mobile/app",
        "apps/mobile/src",
        "apps/peno-ui/src",
    ];
    let mut files = Vec::new();
    let mut stack = Vec::new();
    for root in roots {
        stack.push(repo_root().join(root));
    }
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // TSX test fixtures intentionally hold raw provider/brand markup.
            if matches!(ext, "ts" | "tsx" | "rs") && !name.ends_with(".test.ts") {
                files.push(path);
            }
        }
    }
    files
}

fn is_comment(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.starts_with("/*")
}

#[test]
fn app_ui_has_no_hand_drawn_24px_icons_or_glyph_icons() {
    let glyph_icons = [
        '▾', '▴', '▸', '◂', '›', '‹', '✕', '×', '✓', '✗', '✔', '✖', '☰', '⚙', '⚡', '★', '☆', '●',
        '○', '◆', '◇', '⊕', '⌄', '⌃',
    ];
    let mut violations = Vec::new();

    for path in ui_sources() {
        let text = fs::read_to_string(&path).unwrap();
        let rel = path
            .strip_prefix(repo_root())
            .unwrap()
            .display()
            .to_string();
        for (index, line) in text.lines().enumerate() {
            let line_no = index + 1;
            let raw = line.trim();
            let raw_svg_24 = raw.contains("<svg")
                && (raw.contains("viewBox=\"0 0 24 24\"") || raw.contains("viewBox='0 0 24 24'"));
            if raw_svg_24 {
                violations.push(format!("{rel}:{line_no}: raw 24x24 SVG"));
            }
            if path.extension().and_then(|e| e.to_str()) == Some("tsx")
                && raw.contains("icon=\"<path")
            {
                violations.push(format!("{rel}:{line_no}: hand-drawn TSX icon prop"));
            }
            if path.extension().and_then(|e| e.to_str()) == Some("rs")
                && raw.starts_with("const ICON_")
                && raw.contains("<svg")
            {
                violations.push(format!("{rel}:{line_no}: raw ICON_* constant"));
            }
            if raw.contains("data:image/svg+xml,") && raw.contains("<svg") {
                violations.push(format!("{rel}:{line_no}: unencoded SVG data URI"));
            }
            if !is_comment(line)
                && let Some(glyph) = glyph_icons.iter().find(|c| line.contains(**c))
            {
                violations.push(format!("{rel}:{line_no}: glyph icon {glyph}"));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "UI icons must come from nsh-icon/Lucide (see docs/architecture.md):\n{}",
        violations.join("\n")
    );
}

#[test]
fn current_color_svgs_are_not_rendered_through_image() {
    // `<Image>` paints fixed pixels and cannot inherit the theme's text color,
    // so a `currentColor` mark drawn with it falls back to black and vanishes
    // on dark surfaces. Provider marks must go through `<Icon>` (`svg`).
    let mut violations = Vec::new();
    for path in ui_sources() {
        if path.extension().and_then(|e| e.to_str()) != Some("tsx") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let rel = path
            .strip_prefix(repo_root())
            .unwrap()
            .display()
            .to_string();
        for (index, line) in text.lines().enumerate() {
            if line.contains("<Image")
                && (line.contains("iconSource(") || line.contains("svgSource("))
            {
                violations.push(format!(
                    "{rel}:{}: <Image> cannot tint a currentColor SVG; use <Icon>",
                    index + 1
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "provider marks must render through <Icon> so they follow the theme:\n{}",
        violations.join("\n")
    );
}

#[test]
fn both_apps_declare_nsh_icon_dependencies() {
    for manifest in ["apps/desktop/nsh.json", "apps/mobile/nsh.json"] {
        let text = fs::read_to_string(repo_root().join(manifest)).unwrap();
        assert!(
            text.contains("\"nsh-icon\""),
            "{manifest} is missing nsh-icon"
        );
        assert!(
            text.contains("\"nsh-icon-lucide\""),
            "{manifest} is missing nsh-icon-lucide"
        );
    }
}
