//! Shared voice-input presentation rules: where speech text joins the draft,
//! how a session's growing transcript maps onto the draft, recognition locale
//! selection and user-facing error copy.

/// Maps a system speech recognition error (`SpeechError::as_str`) to concise
/// bilingual copy. `NoSpeech` is not an error to dwell on; callers may choose
/// a softer notice or ignore it.
pub fn error_message(kind: &str, chinese: bool) -> String {
    let text = match kind {
        "not-allowed" => {
            if chinese {
                "麦克风或语音识别权限未开启，请在系统设置中允许 Peno 访问。"
            } else {
                "Microphone or speech recognition access is off. Enable Peno in System Settings."
            }
        }
        "audio-capture" => {
            if chinese {
                "无法使用麦克风，请检查麦克风连接或是否被其他应用占用。"
            } else {
                "The microphone could not be used. Check its connection or whether another app is using it."
            }
        }
        "network" => {
            if chinese {
                "语音识别需要网络连接，请检查网络后重试。"
            } else {
                "Speech recognition needs a network connection. Check your network and try again."
            }
        }
        "language-not-supported" => {
            if chinese {
                "当前语音识别语言不受支持，请切换系统语言后重试。"
            } else {
                "The recognition language is not supported. Change the system language and try again."
            }
        }
        "no-speech" => {
            if chinese {
                "没有听清你说的话，请靠近麦克风再试一次。"
            } else {
                "Didn't catch that. Try speaking closer to the microphone."
            }
        }
        _ => {
            if chinese {
                "语音识别暂不可用，请稍后重试或直接输入文字。"
            } else {
                "Voice input is unavailable right now. Try again later or type your message."
            }
        }
    };
    text.to_owned()
}

/// A user-selectable speech recognition language preference shared by desktop and mobile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechLanguage {
    /// Follow the OS preferred language.
    #[default]
    System,
    ChineseSimplified,
    ChineseTraditional,
    Cantonese,
    EnglishUs,
    Japanese,
    Korean,
}

pub const SPEECH_LANGUAGE_OPTIONS: &[SpeechLanguage] = &[
    SpeechLanguage::System,
    SpeechLanguage::ChineseSimplified,
    SpeechLanguage::ChineseTraditional,
    SpeechLanguage::Cantonese,
    SpeechLanguage::EnglishUs,
    SpeechLanguage::Japanese,
    SpeechLanguage::Korean,
];

impl SpeechLanguage {
    pub fn from_name(name: &str) -> Self {
        match name {
            "zh-CN" => Self::ChineseSimplified,
            "zh-TW" => Self::ChineseTraditional,
            "yue-CN" => Self::Cantonese,
            "en-US" => Self::EnglishUs,
            "ja-JP" => Self::Japanese,
            "ko-KR" => Self::Korean,
            _ => Self::System,
        }
    }

    /// Persisted name (`auto` for System, otherwise the BCP 47 tag).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "auto",
            Self::ChineseSimplified => "zh-CN",
            Self::ChineseTraditional => "zh-TW",
            Self::Cantonese => "yue-CN",
            Self::EnglishUs => "en-US",
            Self::Japanese => "ja-JP",
            Self::Korean => "ko-KR",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::System => "System default",
            Self::ChineseSimplified => "Chinese (Simplified)",
            Self::ChineseTraditional => "Chinese (Traditional)",
            Self::Cantonese => "Cantonese",
            Self::EnglishUs => "English (US)",
            Self::Japanese => "Japanese",
            Self::Korean => "Korean",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::ChineseSimplified => "简体中文",
            Self::ChineseTraditional => "繁体中文",
            Self::Cantonese => "粤语",
            Self::EnglishUs => "英语（美式）",
            Self::Japanese => "日语",
            Self::Korean => "韩语",
        }
    }

    /// Resolve to the BCP 47 tag passed to `SpeechRequest.lang`.
    pub fn resolve(self, system_tag: &str) -> String {
        match self {
            Self::System => normalize_system_tag(system_tag),
            _ => self.as_str().to_owned(),
        }
    }
}

/// Map a system locale tag (e.g. `zh-Hans-CN`, `zh-Hant-TW`, `en`, `ja`) to a
/// concrete BCP 47 tag supported by speech recognizers.
pub fn normalize_system_tag(tag: &str) -> String {
    let lower = tag.to_ascii_lowercase();
    if lower.starts_with("zh") {
        if lower.contains("hant")
            || lower.contains("tw")
            || lower.contains("hk")
            || lower.contains("mo")
        {
            return "zh-TW".into();
        }
        return "zh-CN".into();
    }
    if lower.starts_with("yue") {
        return "yue-CN".into();
    }
    if lower.starts_with("en") {
        return "en-US".into();
    }
    if lower.starts_with("ja") {
        return "ja-JP".into();
    }
    if lower.starts_with("ko") {
        return "ko-KR".into();
    }
    if tag.is_empty() {
        "zh-CN".into()
    } else {
        tag.to_owned()
    }
}

/// Finds a UTF-8 byte boundary for a UTF-16 offset, snapping down to a char
/// boundary when the offset splits a surrogate pair.
pub fn byte_index_from_utf16(text: &str, utf16_offset: u32) -> usize {
    if utf16_offset == u32::MAX {
        return text.len();
    }
    let mut units = 0u32;
    for (idx, ch) in text.char_indices() {
        if units >= utf16_offset {
            return idx;
        }
        units += ch.len_utf16() as u32;
        if units > utf16_offset {
            return idx;
        }
    }
    text.len()
}

/// Joins the recognized transcript onto the draft prefix and suffix around the
/// insertion point, adding a separating space for Latin text when needed.
pub fn compose_transcript(prefix: &str, transcript: &str, suffix: &str) -> (String, u32) {
    let left_needs_space = !prefix.is_empty()
        && prefix
            .chars()
            .last()
            .is_some_and(|c| !c.is_whitespace() && !is_cjk(c))
        && transcript
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && !is_cjk(c));
    let right_needs_space = !suffix.is_empty()
        && suffix.chars().next().is_some_and(|c| !c.is_whitespace())
        && transcript
            .chars()
            .last()
            .is_some_and(|c| !c.is_whitespace() && !is_cjk(c));

    let mut out = String::with_capacity(prefix.len() + transcript.len() + suffix.len() + 2);
    out.push_str(prefix);
    if left_needs_space && !transcript.is_empty() {
        out.push(' ');
    }
    out.push_str(transcript);
    let inserted_end = out.encode_utf16().count() as u32;
    if right_needs_space && !transcript.is_empty() {
        out.push(' ');
    }
    out.push_str(suffix);
    (out, inserted_end)
}

fn is_cjk(ch: char) -> bool {
    ('\u{2E80}'..='\u{9FFF}').contains(&ch) || ('\u{F900}'..='\u{FAFF}').contains(&ch)
}

/// Tracks where live speech is inserted in a draft that the user can also edit.
/// Uncommitted speech occupies `insert_at .. insert_at + spoken_len` and is
/// replaced by new interim results; a manual edit commits the speech so far and
/// moves the insertion point to the user's caret so speech never overwrites edits.
pub struct SpeechInsertSession {
    insert_at: usize,
    spoken_len: usize,
    committed: bool,
    last_heard: String,
}

impl SpeechInsertSession {
    pub fn new(insert_byte: usize) -> Self {
        Self {
            insert_at: insert_byte,
            spoken_len: 0,
            committed: false,
            last_heard: String::new(),
        }
    }

    /// The user manually edited `draft` to `next_draft`; commit any pending speech
    /// and move the insertion point to the user's caret, keeping `last_heard` as
    /// the recognizer baseline so cumulative callbacks append only the delta.
    pub fn on_manual_edit(&mut self, _draft: &str, next_draft: &str, caret_utf16: u32) {
        self.insert_at = byte_index_from_utf16(next_draft, caret_utf16);
        self.spoken_len = 0;
        self.committed = true;
    }

    pub fn apply(&mut self, draft: &str, heard: &str) -> (String, u32) {
        let insert_at = self.insert_at.min(draft.len());
        let start = floor_char_boundary(draft, insert_at);
        let end = floor_char_boundary(draft, (self.insert_at + self.spoken_len).min(draft.len()));
        if start != insert_at {
            self.insert_at = start;
        }

        if !self.committed {
            let (out, _) = compose_transcript(&draft[..start], heard, &draft[end..]);
            let left_pad = if start > 0
                && draft[..start]
                    .chars()
                    .last()
                    .is_some_and(|c| !c.is_whitespace() && !is_cjk(c))
                && heard
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace() && !is_cjk(c))
            {
                1
            } else {
                0
            };
            self.spoken_len = heard.len() + left_pad;
            self.last_heard = heard.to_owned();
            let caret = out[..start + self.spoken_len].encode_utf16().count() as u32;
            return (out, caret);
        }

        // Committed mode: only append newly recognized suffix, never rewrite earlier text.
        let common = common_prefix_len(&self.last_heard, heard);
        let new_part = heard[common..].trim_start().to_owned();
        self.last_heard = heard.to_owned();
        if new_part.is_empty() {
            return (draft.to_owned(), out_caret(draft, start));
        }
        let (out, _) = compose_transcript(&draft[..start], &new_part, &draft[start..]);
        self.spoken_len = new_part.len();
        self.insert_at = start + new_part.len();
        let caret = out_caret(&out, self.insert_at);
        (out, caret)
    }
}

fn common_prefix_len(a: &str, b: &str) -> usize {
    let mut n = 0;
    for (ac, bc) in a.chars().zip(b.chars()) {
        if ac != bc {
            break;
        }
        n += ac.len_utf8();
    }
    n
}

fn floor_char_boundary(text: &str, mut idx: usize) -> usize {
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn out_caret(text: &str, byte_idx: usize) -> u32 {
    text[..byte_idx].encode_utf16().count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offset_maps_to_char_boundary() {
        let text = "你好 world";
        assert_eq!(byte_index_from_utf16(text, 0), 0);
        assert_eq!(byte_index_from_utf16(text, 1), 3); // after 你
        assert_eq!(byte_index_from_utf16(text, 2), 6); // after 你好
        assert_eq!(byte_index_from_utf16(text, u32::MAX), text.len());
    }

    #[test]
    fn compose_inserts_at_caret_with_cjk_and_latin_spacing() {
        let (text, caret) = compose_transcript("帮我修复", "这个 bug", "");
        assert_eq!(text, "帮我修复这个 bug");
        assert_eq!(caret, text.encode_utf16().count() as u32);

        let (text, caret) = compose_transcript("fix ", "the crash", " now");
        assert_eq!(text, "fix the crash now");
        assert_eq!(caret, "fix the crash".encode_utf16().count() as u32);

        let (text, _) = compose_transcript("fix", "crash", "");
        assert_eq!(text, "fix crash");
    }

    #[test]
    fn speech_language_defaults_to_system_and_maps_locales() {
        assert_eq!(SpeechLanguage::default(), SpeechLanguage::System);
        assert_eq!(SpeechLanguage::from_name("auto"), SpeechLanguage::System);
        assert_eq!(SpeechLanguage::from_name("ja-JP"), SpeechLanguage::Japanese);
        assert_eq!(SpeechLanguage::from_name("bogus"), SpeechLanguage::System);

        assert_eq!(SpeechLanguage::System.resolve("zh-Hans-CN"), "zh-CN");
        assert_eq!(SpeechLanguage::System.resolve("zh-Hant-TW"), "zh-TW");
        assert_eq!(SpeechLanguage::System.resolve("en-GB"), "en-US");
        assert_eq!(SpeechLanguage::System.resolve("ja"), "ja-JP");
        assert_eq!(SpeechLanguage::Cantonese.resolve("en-US"), "yue-CN");
    }

    #[test]
    fn manual_edit_commits_prior_speech_and_appends_only_new_words() {
        let mut session = SpeechInsertSession::new(0);
        let (d1, _) = session.apply("", "今天天气");
        assert_eq!(d1, "今天天气");
        let (d2, _) = session.apply(&d1, "今天天气很好");
        assert_eq!(d2, "今天天气很好");

        // User types "请帮我总结：" before the speech; caret moves to the end.
        let edited = format!("请帮我总结：{d2}");
        let edited_caret = edited.encode_utf16().count() as u32;
        session.on_manual_edit(&d2, &edited, edited_caret);
        let (d3, _) = session.apply(&edited, "今天天气很好，我们出去走走");
        assert_eq!(d3, "请帮我总结：今天天气很好，我们出去走走");
        let (d4, _) = session.apply(&d3, "今天天气很好，我们出去走走吧");
        assert_eq!(d4, "请帮我总结：今天天气很好，我们出去走走吧");
    }
}
