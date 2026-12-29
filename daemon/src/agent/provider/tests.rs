use super::*;
use crate::agent::events::AttachmentKind;

#[test]
fn provider_catalog_matches_bundled_icons() {
    let kinds: Vec<&str> = ALL_PROVIDERS.iter().map(|kind| kind.as_str()).collect();
    assert_eq!(kinds, peno_provider_icons::PROVIDER_IDS);
    for kind in ALL_PROVIDERS {
        assert!(peno_provider_icons::svg(kind.as_str()).is_some());
        assert_eq!(ProviderKind::from_name(kind.as_str()), Some(*kind));
    }
}

fn capability_flags(kind: ProviderKind) -> [bool; 8] {
    let caps = kind.capabilities();
    [
        caps.reports_effort_with_models,
        caps.permission_mode_at_start,
        caps.defers_permission_mode_until_session,
        caps.effort_in_launch_args,
        caps.defers_effort_until_session,
        caps.effort_tracks_model_config,
        caps.defers_model_until_session,
        caps.defers_prompt_until_session_ready,
    ]
}

#[test]
fn provider_capabilities_match_expected_matrix() {
    let expected = [
        (
            ProviderKind::Claude,
            [false, true, false, true, false, false, false, false],
        ),
        (
            ProviderKind::Pi,
            [false, false, false, false, false, false, false, false],
        ),
        (
            ProviderKind::Codex,
            [false, true, false, false, false, false, false, false],
        ),
        (
            ProviderKind::Qoder,
            [true, false, true, false, true, true, true, true],
        ),
        (
            ProviderKind::CodeBuddy,
            [true, false, true, false, true, true, true, true],
        ),
        (
            ProviderKind::Antigravity,
            [true, false, true, false, true, false, true, true],
        ),
        (
            ProviderKind::CommandCode,
            [true, false, true, false, true, true, true, true],
        ),
        (
            ProviderKind::OpenCode,
            [true, false, true, false, true, true, true, true],
        ),
        (
            ProviderKind::Dsh,
            [true, false, true, false, true, true, true, true],
        ),
        (
            ProviderKind::Fx,
            [true, false, true, false, true, true, true, true],
        ),
    ];
    for (kind, flags) in expected {
        assert_eq!(capability_flags(kind), flags, "{kind:?}");
    }
}

#[test]
fn provider_instances_follow_the_capability_table() {
    for &kind in ALL_PROVIDERS {
        let prov = provider(kind);
        let actual = [
            prov.reports_effort_with_models(),
            prov.permission_mode_at_start(),
            prov.defers_permission_mode_until_session(),
            prov.effort_in_launch_args(),
            prov.defers_effort_until_session(),
            prov.effort_tracks_model_config(),
            prov.defers_model_until_session(),
            prov.defers_prompt_until_session_ready(),
        ];
        assert_eq!(actual, capability_flags(kind), "{kind:?}");
    }
}

#[test]
fn base64_encodes_padded_and_unpadded_inputs() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");
}

struct NoopAdapter;

impl SessionAdapter for NoopAdapter {
    fn parse_line(&mut self, _line: &str) -> Vec<AgentEvent> {
        Vec::new()
    }
}

struct StubProvider;

impl Provider for StubProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Claude
    }

    fn program(&self) -> String {
        "stub-cli".to_owned()
    }

    fn launch_env(&self) -> Vec<(String, String)> {
        vec![
            ("SHARED".to_owned(), "fallback".to_owned()),
            ("ONLY".to_owned(), "fallback".to_owned()),
        ]
    }

    fn launch_args(
        &self,
        resume: Option<&str>,
        effort: Option<&str>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(resume) = resume {
            args.extend(["--resume".to_owned(), resume.to_owned()]);
        }
        if let Some(effort) = effort {
            args.extend(["--effort".to_owned(), effort.to_owned()]);
        }
        args
    }

    fn permission_modes(&self) -> &'static [PermissionMode] {
        &[]
    }

    fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(NoopAdapter)
    }

    fn user_message_line(
        &self,
        _text: &str,
        _session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        None
    }

    fn allow_line(
        &self,
        _request_id: &str,
        _raw_id: Option<&Value>,
        _input: &Value,
    ) -> Option<String> {
        None
    }

    fn deny_line(
        &self,
        _request_id: &str,
        _raw_id: Option<&Value>,
        _message: &str,
    ) -> Option<String> {
        None
    }

    fn interrupt_line(
        &self,
        _session_id: Option<&str>,
        _turn_id: Option<&str>,
    ) -> Option<String> {
        None
    }

    fn models_request_line(&self) -> String {
        String::new()
    }

    fn set_model_line(&self, _session_id: Option<&str>, _model: &ModelInfo) -> Option<String> {
        None
    }

    fn list_sessions(&self, _cwd: &Path) -> Vec<String> {
        Vec::new()
    }

    fn load_history(&self, _cwd: &Path, _session_id: &str) -> Option<LoadedHistory> {
        None
    }
}

#[test]
fn launch_command_parses_quotes_and_rejects_shell_syntax() {
    let parsed =
        parse_launch_command(r#"/opt/my wrapper --profile "work mode" --flag='a b'"#).unwrap();
    assert_eq!(parsed.program, "/opt/my");
    assert_eq!(
        parsed.prefix_args,
        vec!["wrapper", "--profile", "work mode", "--flag=a b"]
    );
    assert!(parse_launch_command("   ").is_none());
    assert!(parse_launch_command("wrapper; rm -rf /").is_none());
    assert!(parse_launch_command("wrapper $(whoami)").is_none());
    assert!(parse_launch_command("wrapper `id`").is_none());
    assert!(parse_launch_command("wrapper | cat").is_none());
    assert!(parse_launch_command("wrapper 'unterminated").is_none());
}

#[cfg(windows)]
#[test]
fn launch_command_preserves_windows_paths() {
    let parsed =
        parse_launch_command(r#""C:\Program Files\agent.cmd" C:\data\profile"#).unwrap();
    assert_eq!(parsed.program, r"C:\Program Files\agent.cmd");
    assert_eq!(parsed.prefix_args, [r"C:\data\profile"]);
}

#[test]
fn env_lines_parse_values_and_skip_comments() {
    let pairs = parse_env_lines(
        "# comment\n\nA=1\nB = two words \nC=\"quoted value\"\nD='single'\nINVALID\nE=\n",
    );
    assert_eq!(
        pairs,
        vec![
            ("A".to_owned(), "1".to_owned()),
            ("B".to_owned(), "two words".to_owned()),
            ("C".to_owned(), "quoted value".to_owned()),
            ("D".to_owned(), "single".to_owned()),
            ("E".to_owned(), String::new()),
        ]
    );
    assert_eq!(
        parse_env_lines("A=1 B=\"two words\" C='three words'"),
        vec![
            ("A".to_owned(), "1".to_owned()),
            ("B".to_owned(), "two words".to_owned()),
            ("C".to_owned(), "three words".to_owned()),
        ]
    );
    assert!(parse_env_lines("# only a comment").is_empty());
}

#[test]
fn resolve_launch_applies_command_and_env_overrides() {
    let provider = StubProvider;
    let base = resolve_launch(
        &provider,
        &LaunchConfig::default(),
        Some("/usr/local/bin/stub".to_owned()),
        Some("sid-1"),
        Some("high"),
        PermissionMode::Ask,
        None,
    );
    assert_eq!(base.program, "/usr/local/bin/stub");
    assert_eq!(base.args, vec!["--resume", "sid-1", "--effort", "high"]);
    assert_eq!(
        base.env,
        vec![
            ("SHARED".to_owned(), "fallback".to_owned()),
            ("ONLY".to_owned(), "fallback".to_owned()),
        ]
    );

    let launch = LaunchConfig {
        command: r#"/tmp/wrapper --profile "work mode""#.to_owned(),
        arguments: r#"--extra "two words""#.to_owned(),
        env: "# gateway\nSHARED=override\nEXTRA='two words'\n".to_owned(),
        effort: "high".to_owned(),
    };
    let resolved = resolve_launch(
        &provider,
        &launch,
        Some("/usr/local/bin/stub".to_owned()),
        Some("sid-2"),
        None,
        PermissionMode::Ask,
        None,
    );
    assert_eq!(resolved.program, "/tmp/wrapper");
    assert_eq!(
        resolved.args,
        vec![
            "--profile",
            "work mode",
            "--resume",
            "sid-2",
            "--extra",
            "two words"
        ]
    );
    assert_eq!(
        resolved.env,
        vec![
            ("ONLY".to_owned(), "fallback".to_owned()),
            ("SHARED".to_owned(), "override".to_owned()),
            ("EXTRA".to_owned(), "two words".to_owned()),
        ]
    );

    let invalid = LaunchConfig {
        command: "wrapper | cat".to_owned(),
        arguments: String::new(),
        env: "SHARED=override".to_owned(),
        effort: String::new(),
    };
    let fallback = resolve_launch(
        &provider,
        &invalid,
        None,
        None,
        None,
        PermissionMode::Ask,
        None,
    );
    assert_eq!(fallback.program, "stub-cli");
    assert_eq!(
        fallback.env,
        vec![
            ("ONLY".to_owned(), "fallback".to_owned()),
            ("SHARED".to_owned(), "override".to_owned()),
        ]
    );
}

#[test]
fn resolve_launch_injects_configured_proxy_env_before_launch_overrides() {
    let provider = StubProvider;
    let proxy = crate::proxy::ProxyConfig::from_settings("http://127.0.0.1:7890", "*.internal")
        .expect("proxy config");
    let base = resolve_launch(
        &provider,
        &LaunchConfig::default(),
        Some("/usr/local/bin/stub".to_owned()),
        None,
        None,
        PermissionMode::Ask,
        Some(&proxy),
    );
    let value = |env: &[(String, String)], key: &str| -> Option<String> {
        env.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    for key in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        assert_eq!(
            value(&base.env, key).as_deref(),
            Some("http://127.0.0.1:7890"),
            "{key}"
        );
    }
    for key in ["NO_PROXY", "no_proxy"] {
        assert_eq!(
            value(&base.env, key).as_deref(),
            Some("localhost,127.0.0.1,::1,*.internal"),
            "{key}"
        );
    }

    let launch = LaunchConfig {
        env: "HTTPS_PROXY=http://override.local:9".to_owned(),
        ..LaunchConfig::default()
    };
    let overridden = resolve_launch(
        &provider,
        &launch,
        None,
        None,
        None,
        PermissionMode::Ask,
        Some(&proxy),
    );
    assert_eq!(
        value(&overridden.env, "HTTPS_PROXY").as_deref(),
        Some("http://override.local:9")
    );
    assert_eq!(
        value(&overridden.env, "HTTP_PROXY").as_deref(),
        Some("http://127.0.0.1:7890")
    );
}

#[test]
fn model_catalog_policy_differs_for_dynamic_providers() {
    assert_eq!(
        ProviderKind::Pi.model_catalog_ttl_ms(),
        15 * 60 * 1000,
        "Pi lists can change through models.json/extensions"
    );
    assert_eq!(ProviderKind::Codex.model_catalog_ttl_ms(), 15 * 60 * 1000);
    assert_eq!(
        ProviderKind::OpenCode.model_catalog_ttl_ms(),
        15 * 60 * 1000
    );
    assert_eq!(
        ProviderKind::Claude.model_catalog_ttl_ms(),
        6 * 60 * 60 * 1000
    );
}

#[test]
fn model_catalog_failure_delay_backs_off_and_caps() {
    assert_eq!(ProviderKind::Claude.catalog_failure_delay_ms(1), 30 * 1000);
    assert_eq!(ProviderKind::Claude.catalog_failure_delay_ms(2), 60 * 1000);
    assert_eq!(ProviderKind::Claude.catalog_failure_delay_ms(3), 120 * 1000);
    assert_eq!(
        ProviderKind::Claude.catalog_failure_delay_ms(10),
        15 * 60 * 1000,
        "failure backoff caps at 15 minutes"
    );
}

#[test]
fn attachment_paths_are_appended_to_prompt() {
    let attachments = vec![
        InputAttachment {
            name: "notes.txt".to_owned(),
            mime: "text/plain".to_owned(),
            kind: AttachmentKind::Text,
            path: Some("notes.txt".to_owned()),
            data: None,
        },
        InputAttachment {
            name: "shot.png".to_owned(),
            mime: "image/png".to_owned(),
            kind: AttachmentKind::Image,
            path: Some("shot.png".to_owned()),
            data: None,
        },
    ];
    let prompt = prompt_with_attachment_paths("check these", &attachments);
    assert!(prompt.starts_with("check these\n\nAttached files:\n- @notes.txt"));
    assert!(prompt.contains("[image: shot.png] @shot.png"));
}
