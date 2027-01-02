//! Inline skill completion. The desktop owns discovery and invocation syntax;
//! the phone edits only the token at the native input's UTF-16 caret.
use super::*;
use nsh_base::{CommandApi, CommandItem};
use nsh_core::keymap::When;
use probe::app::{SlashGroup, SlashOption};

#[derive(Default, Clone, PartialEq)]
pub(super) struct Catalog {
    pub items: Vec<SlashOption>,
    pub complete: bool,
}

#[derive(Clone, PartialEq, Debug)]
struct Trigger {
    range: std::ops::Range<usize>,
    query: String,
}

fn trigger(text: &str, caret: u32) -> Option<Trigger> {
    let mut units = 0;
    let end = text
        .char_indices()
        .find_map(|(i, ch)| {
            units += ch.len_utf16() as u32;
            (units > caret).then_some(i)
        })
        .unwrap_or(text.len());
    let token = text[..end].rsplit(char::is_whitespace).next()?;
    let query = token.strip_prefix('/')?;
    let suffix = text[end..].split(char::is_whitespace).next()?;
    if query.contains(['/', '\\']) || suffix.contains(['/', '\\']) {
        return None;
    }
    Some(Trigger {
        range: end - token.len()..end + suffix.len(),
        query: query.to_ascii_lowercase(),
    })
}

fn complete(mut text: String, trigger: Trigger, token: &str) -> (String, u32) {
    let start = trigger.range.start;
    let space = !text[trigger.range.end..].starts_with(char::is_whitespace);
    text.replace_range(trigger.range, token);
    let end = start + token.len();
    if space {
        text.insert(end, ' ');
    }
    let caret = text[..end].encode_utf16().count() as u32 + u32::from(text[end..].starts_with(' '));
    (text, caret)
}

fn group_label(group: SlashGroup) -> &'static str {
    match group {
        SlashGroup::Local => crate::i18n::tr("Local", "本地"),
        SlashGroup::Agent => crate::i18n::tr("Agent", "智能体"),
        SlashGroup::Skill => crate::i18n::skills_title(),
    }
}

fn command_name(text: &str) -> Option<&str> {
    let token = text.trim().split(char::is_whitespace).next()?;
    token.strip_prefix('/')
}

pub(super) fn is_model_command(text: &str) -> bool {
    command_name(text).is_some_and(|name| name.eq_ignore_ascii_case("model"))
}

fn suggestions(catalog: &Catalog, query: &str) -> Vec<CommandItem> {
    let mut matches = Vec::new();
    for option in &catalog.items {
        let name = option
            .token
            .trim_start_matches(['/', '$'])
            .to_ascii_lowercase();
        let rank = if query.is_empty() || name == query {
            0
        } else if name.starts_with(query) {
            1
        } else if name.contains(query) {
            2
        } else if option.description.to_ascii_lowercase().contains(query) {
            3
        } else {
            continue;
        };
        let group = match option.group {
            SlashGroup::Local => 0,
            SlashGroup::Agent => 1,
            SlashGroup::Skill => 2,
        };
        matches.push((group, if group == 2 { rank } else { 0 }, option));
    }
    matches.sort_by_key(|(group, rank, _)| (*group, *rank));
    matches
        .into_iter()
        .take(42)
        .map(|(_, _, option)| {
            let label = if option.description.is_empty() {
                option.token.clone()
            } else {
                format!("{} — {}", option.token, option.description)
            };
            CommandItem::new(option.token.clone(), label)
                .group(group_label(option.group))
                .keywords([option.description.clone()])
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct Picker {
    chat: Chat,
    pub focused: Signal<bool>,
    pub composing: Signal<bool>,
    pub caret: Signal<Option<u32>>,
    dismissed: Signal<bool>,
    active: Memo<Option<Trigger>>,
    items: Memo<Vec<CommandItem>>,
    highlighted: Signal<Option<SharedString>>,
}

impl Picker {
    pub fn new(chat: Chat) -> Self {
        let focused = signal(false);
        let composing = signal(false);
        let caret = signal(Some(u32::MAX));
        let dismissed = signal(false);
        let active = computed(move || {
            if !focused.get()
                || dismissed.get()
                || composing.get()
                || chat.voice.active.get()
                || chat.sending.get()
                || !chat.capabilities.with(|c| c.skills)
                || chat.phase.get() != Phase::Online
                || chat.sheet_open.get()
                || chat.attach_sheet_open.get()
            {
                return None;
            }
            let caret = caret.get()?;
            chat.draft.with(|draft| trigger(draft, caret))
        });
        // Wait for the single command slot rather than losing a trigger during a refresh.
        effect(move || {
            if active.with(Option::is_none)
                || chat.pending.get()
                || !chat.error.with(String::is_empty)
            {
                return;
            }
            let Some(offset) = chat.skills.with(|c| (!c.complete).then_some(c.items.len())) else {
                return;
            };
            let Some(session) = chat.current.with_untracked(|s| s.as_ref().map(|s| s.id)) else {
                return;
            };
            // `request` writes `error`/`sending`/`pending`, so dispatch it outside
            // the reactive run instead of writing signals from inside an effect.
            spawn(async move {
                if chat.pending.get_untracked()
                    || !chat.error.with_untracked(String::is_empty)
                    || !chat
                        .skills
                        .with_untracked(|c| !c.complete && c.items.len() == offset)
                    || chat.current.with_untracked(|s| s.as_ref().map(|s| s.id)) != Some(session)
                {
                    return;
                }
                chat.request(Command::Skills { session, offset });
            });
        });
        let items = computed(move || {
            active.with(|t| match t {
                Some(t) => chat.skills.with(|catalog| suggestions(catalog, &t.query)),
                None => Vec::new(),
            })
        });
        Self {
            chat,
            focused,
            composing,
            caret,
            dismissed,
            active,
            items,
            highlighted: signal(None),
        }
    }

    pub fn changed(self, text: &str) {
        self.caret.set(Some(u32::MAX));
        self.dismissed.set(false);
        self.chat.set_draft(text.to_owned());
    }

    fn pick(self, token: &SharedString) {
        if token == "/model" {
            self.dismissed.set(true);
            self.chat.open_model_picker();
            return;
        }
        let Some(trigger) = self.active.get_untracked() else {
            return;
        };
        let (draft, caret) = complete(self.chat.draft.get_untracked(), trigger, token);
        let picked_skill = self.chat.skills.with_untracked(|catalog| {
            catalog
                .items
                .iter()
                .find(|option| option.token == token.as_ref())
                .filter(|option| option.group == SlashGroup::Skill)
                .map(|option| option.token.clone())
        });
        self.dismissed.set(true);
        self.chat.set_draft(draft);
        self.chat.picked_skill.set(picked_skill);
        self.caret.set(Some(caret));
        self.chat.focus_composer(Some(caret));
    }

    pub fn has_matches(self) -> bool {
        !self.items.with(Vec::is_empty)
    }

    pub fn accept(self) {
        if let Some(token) = self.highlighted.get_untracked() {
            self.pick(&token);
        }
    }

    pub fn visible(self) -> bool {
        self.active.with(Option::is_some)
    }

    pub fn panel(self) -> impl IntoElement {
        when(
            move || self.visible(),
            move || {
                let menu = component_ref::<nsh_base::Command>();
                let dismiss = move || self.dismissed.set(true);
                let options = |repeat| KeyOptions {
                    when: When::Always,
                    repeat,
                    for_focus: true,
                    ..Default::default()
                };
                on_key_with("escape", options(false), move |_| dismiss());
                effect(move || {
                    if !self.has_matches() {
                        return;
                    }
                    on_key_with("tab", options(false), move |_| self.accept());
                    for (key, down) in [("down", true), ("up", false)] {
                        on_key_with(key, options(true), move |_| {
                            let selected = self.highlighted.get_untracked();
                            let next = self.items.with_untracked(|items| {
                                let index = items
                                    .iter()
                                    .position(|i| Some(&i.id) == selected.as_ref())?;
                                let step = if down { 1 } else { items.len() - 1 };
                                Some(items[(index + step) % items.len()].id.to_string())
                            });
                            if let (Some(api), Some(next)) = (menu.api::<CommandApi>(), next) {
                                api.highlight(next);
                            }
                        });
                    }
                });
                crate::ui::skill_menu(
                    self.items,
                    move || {
                        self.active
                            .with(|t| t.as_ref().map(|t| t.query.clone().into()))
                    },
                    move || {
                        self.chat
                            .skills
                            .with(|c| crate::i18n::skills_status(!c.complete, c.items.is_empty()))
                    },
                    menu,
                    self.highlighted,
                    move |token| self.pick(token),
                    dismiss,
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[test]
    fn replaces_only_the_slash_word_at_a_utf16_caret() {
        for draft in [
            "a/b",
            "//",
            "https://example.org",
            "/tmp/a",
            "/a\\b",
            "/ship now",
        ] {
            assert!(trigger(draft, u32::MAX).is_none(), "{draft}");
        }
        let draft = "请\u{20000} /depl now";
        let t = trigger(draft, 7).unwrap();
        assert_eq!(t.query, "de");
        assert_eq!(
            complete(draft.into(), t, "$deploy"),
            ("请\u{20000} $deploy now".into(), 12)
        );
    }

    #[component]
    fn Fixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.capabilities.set(Capabilities {
            skills: true,
            ..Default::default()
        });
        chat.current.set(Some(Session {
            id: 7,
            title: "Demo".into(),
            agent: "Fake".into(),
            agent_id: None,
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        let (tx, mut rx) = mpsc::channel(1);
        chat.commands.replace(Some(tx));
        let sent = signal(String::new());
        spawn(async move {
            while let Some(command) = rx.recv().await {
                match command {
                    Command::Skills { session: 7, offset } => {
                        let (token, description, group) = match offset {
                            0 => ("/help", "Show available commands", SlashGroup::Local),
                            1 => ("/context", "Show current context usage", SlashGroup::Local),
                            2 => ("/clear", "Start a fresh session", SlashGroup::Local),
                            3 => ("/model", "Choose the model", SlashGroup::Local),
                            4 => ("/review", "Review the change", SlashGroup::Agent),
                            5 => ("$ship", "Deploy a release", SlashGroup::Skill),
                            _ => panic!("unexpected page"),
                        };
                        batch(|| {
                            chat.pending.set(false);
                            chat.apply(
                                View::Skills {
                                    session: 7,
                                    options: vec![SlashOption {
                                        token: token.into(),
                                        description: description.into(),
                                        group,
                                        local: matches!(group, SlashGroup::Local),
                                    }],
                                    has_more: offset < 5,
                                },
                                false,
                            );
                        });
                    }
                    Command::Send { text, .. } => sent.set(format!("Sent: {text}")),
                    _ => panic!("unexpected command"),
                }
            }
        });
        view()
            .flex_1()
            .child(chat.conversation())
            .child(text(move || sent.get()))
    }

    fn start() -> Headless {
        Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Fixture>())).unwrap()
    }

    const INPUT: &str = "id:chat-input";

    #[test]
    fn slash_filters_paged_skills_and_tap_only_edits_the_draft() -> Result<(), String> {
        let mut app = start();
        app.wait_for(INPUT)?;
        app.type_text(INPUT, "请 / ")?;
        assert!(!app.screen().matches("id:chat-skills")?);
        app.type_text(INPUT, "/")?;
        app.wait_for("/help")?;
        app.wait_for("$ship")?;
        assert_eq!(app.screen().count("role:option")?, 6);
        let bounds = |id| app.screen().layout(id).unwrap().unwrap().bounds;
        let panel = bounds("id:chat-skills");
        let composer = bounds("id:chat-composer");
        assert_eq!(panel.origin.x, composer.origin.x);
        assert_eq!(panel.right(), composer.right());
        assert!(panel.bottom() <= composer.origin.y);
        assert!(bounds("id:chat-skills-close").size.width >= px(48.));
        assert!(bounds("role:option >> nth=0").size.height >= px(48.));
        app.type_text(INPUT, "DEP")?;
        app.wait_for_gone("/clear", Duration::from_secs(2))?;
        app.press("role:option[$ship — Deploy a release]")?;
        app.wait_for_gone("id:chat-skills", Duration::from_secs(2))?;
        assert_eq!(app.screen().input_text(INPUT)?, Some("请 / $ship "));
        app.type_text(INPUT, "staging")?;
        app.press("id:chat-send")?;
        app.wait_for("text:Sent: 请 / $ship staging")
    }

    #[test]
    fn keyboard_completion_ime_and_dismissal_keep_the_composer_usable() -> Result<(), String> {
        let mut app = start();
        app.wait_for(INPUT)?;
        app.type_text(INPUT, "/")?;
        app.wait_for("$ship")?;
        for _ in 0..5 {
            app.press_key("down")?;
        }
        app.submit(INPUT)?;
        assert_eq!(app.screen().input_text(INPUT)?, Some("$ship "));
        app.submit(INPUT)?;
        app.type_text(INPUT, "/zz")?;
        app.wait_for("No matching commands or skills.")?;
        app.press("label:Close command and skill suggestions")?;
        app.wait_for_gone("id:chat-skills", Duration::from_secs(2))?;
        assert_eq!(app.screen().input_text(INPUT)?, Some("$ship \n/zz"));
        app.clear(INPUT)?;
        app.type_text(INPUT, "/cl")?;
        app.compose(INPUT, "ni")?;
        assert!(!app.screen().matches("id:chat-skills")?);
        app.compose(INPUT, "")?;
        app.wait_for("/clear")?;
        app.press_key("escape")?;
        app.wait_for_gone("id:chat-skills", Duration::from_secs(2))?;
        app.type_text(INPUT, "e")?;
        app.press_key("tab")?;
        assert_eq!(app.screen().input_text(INPUT)?, Some("/clear "));
        Ok(())
    }

    #[test]
    fn send_dismisses_keyboard_and_reply_does_not_refocus_input() -> Result<(), String> {
        #[component]
        fn ReplyFixture() -> impl IntoElement {
            let chat = Chat::new(signal(vec![Route::Home]));
            chat.phase.set(Phase::Online);
            chat.current.set(Some(Session {
                id: 7,
                title: "Demo".into(),
                agent: "Fake".into(),
                agent_id: None,
                last_message: None,
                status: Status::Idle,
                writable: true,
                pinned: false,
                draft: false,
                updated_at_ms: None,
            }));
            let (tx, mut rx) = mpsc::channel(1);
            chat.commands.replace(Some(tx));
            spawn(async move {
                while let Some(command) = rx.recv().await {
                    if let Command::Send { session, text, .. } = command {
                        batch(|| {
                            chat.sending.set(false);
                            chat.pending.set(false);
                            chat.apply(
                                View::Conversation {
                                    session: Session {
                                        id: session,
                                        title: "Demo".into(),
                                        agent: "Fake".into(),
                                        agent_id: None,
                                        last_message: None,
                                        status: Status::Running,
                                        writable: true,
                                        pinned: false,
                                        draft: false,
                                        updated_at_ms: None,
                                    },
                                    messages: vec![Message::User {
                                        id: 1,
                                        text,
                                        thumbnails: Vec::new(),
                                    }],
                                    interaction: None,
                                    queued: Vec::new(),
                                    queue_paused: false,
                                    can_steer: false,
                                    steering_id: None,
                                    steer_interrupts: false,
                                    controls: Box::new(empty_controls()),
                                    has_more: false,
                                    truncated: false,
                                    capabilities: Capabilities::default(),
                                },
                                true,
                            );
                        });
                    }
                }
            });
            view().flex_1().child(chat.conversation())
        }

        let mut app = Headless::start(EngineConfig::new(
            nsh_testing::windowed_root::<ReplyFixture>(),
        ))
        .map_err(|e| e.to_string())?;
        app.wait_for(INPUT)?;
        app.type_text(INPUT, "hello")?;
        app.clear_commands();
        app.press("id:chat-send")?;
        assert!(app.screen().sent(&nsh_core::Command::Blur));
        app.wait_for_gone("Sending…", Duration::from_secs(2))?;
        assert!(!app.screen().sent(&nsh_core::Command::Focus));
        Ok(())
    }

    #[test]
    fn loading_skills_does_not_write_signals_inside_an_effect() -> Result<(), String> {
        use std::sync::{Mutex, Once};

        static INIT: Once = Once::new();
        static WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
        struct ReactiveLogger;
        impl log::Log for ReactiveLogger {
            fn enabled(&self, metadata: &log::Metadata) -> bool {
                metadata.target() == "nsh_core::reactive" && metadata.level() <= log::Level::Warn
            }
            fn log(&self, record: &log::Record) {
                if self.enabled(record.metadata()) {
                    WARNINGS
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .push(record.args().to_string());
                }
            }
            fn flush(&self) {}
        }
        INIT.call_once(|| {
            let _ = log::set_logger(&ReactiveLogger);
            log::set_max_level(log::LevelFilter::Warn);
        });
        WARNINGS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();

        let mut app = start();
        app.wait_for(INPUT)?;
        app.type_text(INPUT, "/")?;
        app.wait_for("/help")?;
        app.wait_for("$ship")?;

        let warnings = WARNINGS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        assert!(
            warnings.is_empty(),
            "reactive warnings while loading skills: {}",
            warnings.join("; ")
        );
        Ok(())
    }
}
