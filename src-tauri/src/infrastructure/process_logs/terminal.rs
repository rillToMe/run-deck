use crate::application::{LogStyle, LogStyleRange};

pub(super) const MAX_NORMALIZED_BYTES: usize = 64 * 1024;
pub(super) const MAX_ENTRY_STYLES: usize = 128;
pub(super) const OMITTED_LINE: &str = "[output omitted: line exceeded 64 KiB]\n";

#[derive(Default)]
pub(super) struct NormalizedText {
    pub content: String,
    pub styles: Vec<LogStyleRange>,
    pub truncated: bool,
    pub controls_removed: bool,
    pub redacted: bool,
    pub original_bytes: u64,
    pub(super) utf16_length: usize,
    pub(super) styles_limited: bool,
}

impl NormalizedText {
    pub fn push(&mut self, character: char, style: LogStyle) {
        if self.truncated {
            return;
        }
        if self.content.len() + character.len_utf8() > MAX_NORMALIZED_BYTES {
            self.styles.clear();
            self.truncated = true;
            return;
        }
        let start = self.utf16_length;
        self.content.push(character);
        self.utf16_length += character.len_utf16();
        if style == LogStyle::default() || self.styles_limited {
            return;
        }
        if let Some(last) = self.styles.last_mut()
            && last.end == start
            && last.style == style
        {
            last.end = self.utf16_length;
        } else if self.styles.len() < MAX_ENTRY_STYLES {
            self.styles.push(LogStyleRange {
                start,
                end: self.utf16_length,
                style,
            });
        } else {
            self.styles.clear();
            self.styles_limited = true;
        }
    }

    pub fn finish_omitted(&mut self) {
        if self.truncated {
            self.content = OMITTED_LINE.to_owned();
            self.styles.clear();
        }
    }

    pub fn append(&mut self, mut next: Self) {
        let offset = self.utf16_length;
        self.utf16_length += next.content.encode_utf16().count();
        self.content.push_str(&next.content);
        if self.styles.len() + next.styles.len() <= MAX_ENTRY_STYLES && !self.styles_limited {
            for range in &mut next.styles {
                range.start += offset;
                range.end += offset;
            }
            self.styles.extend(next.styles);
        } else {
            self.styles.clear();
            self.styles_limited = true;
        }
        self.original_bytes = self.original_bytes.saturating_add(next.original_bytes);
        self.truncated |= next.truncated;
        self.redacted |= next.redacted;
        self.controls_removed |= next.controls_removed;
    }
}

#[derive(Default)]
enum EscapeState {
    #[default]
    Ground,
    Escape,
    Intermediate,
    Csi {
        parameters: String,
        valid: bool,
    },
    String {
        osc: bool,
        escaped: bool,
    },
}

#[derive(Default)]
pub(super) struct TerminalDecoder {
    state: EscapeState,
    utf8: Vec<u8>,
    expected: usize,
    style: LogStyle,
    carriage_return: bool,
    pub controls_removed: bool,
}

impl TerminalDecoder {
    pub fn feed(&mut self, byte: u8, emit: &mut impl FnMut(char, LogStyle)) {
        if !matches!(self.state, EscapeState::Ground) {
            self.escape(byte);
            return;
        }
        if !self.utf8.is_empty() {
            if byte & 0xc0 == 0x80 {
                self.utf8.push(byte);
                if self.utf8.len() == self.expected {
                    let character = std::str::from_utf8(&self.utf8)
                        .ok()
                        .and_then(|value| value.chars().next())
                        .unwrap_or('\u{fffd}');
                    self.utf8.clear();
                    self.character(character, emit);
                }
                return;
            }
            self.utf8.clear();
            self.character('\u{fffd}', emit);
        }
        match byte {
            0xc2..=0xdf => {
                self.expected = 2;
                self.utf8.push(byte);
            }
            0xe0..=0xef => {
                self.expected = 3;
                self.utf8.push(byte);
            }
            0xf0..=0xf4 => {
                self.expected = 4;
                self.utf8.push(byte);
            }
            0x80..=0x9f => self.character(char::from(byte), emit),
            0xa0..=0xff => self.character('\u{fffd}', emit),
            _ => self.character(char::from(byte), emit),
        }
    }

    pub fn finish(&mut self, emit: &mut impl FnMut(char, LogStyle)) {
        if !self.utf8.is_empty() {
            self.utf8.clear();
            self.character('\u{fffd}', emit);
        }
    }

    fn character(&mut self, character: char, emit: &mut impl FnMut(char, LogStyle)) {
        match character {
            '\u{1b}' => {
                self.controls_removed = true;
                self.state = EscapeState::Escape;
            }
            '\u{9b}' => {
                self.controls_removed = true;
                self.state = EscapeState::Csi {
                    parameters: String::new(),
                    valid: true,
                };
            }
            '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                self.controls_removed = true;
                self.state = EscapeState::String {
                    osc: character == '\u{9d}',
                    escaped: false,
                };
            }
            '\r' => {
                emit('\n', self.style);
                self.carriage_return = true;
            }
            '\n' if self.carriage_return => self.carriage_return = false,
            '\n' | '\t' => {
                self.carriage_return = false;
                emit(character, self.style);
            }
            '\u{061c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => self.controls_removed = true,
            value if value.is_control() => self.controls_removed = true,
            value => {
                self.carriage_return = false;
                emit(value, self.style);
            }
        }
    }

    fn escape(&mut self, byte: u8) {
        let mut next = None;
        match &mut self.state {
            EscapeState::Ground => {}
            EscapeState::Escape => {
                next = Some(match byte {
                    b'[' => EscapeState::Csi {
                        parameters: String::new(),
                        valid: true,
                    },
                    b']' | b'P' | b'X' | b'^' | b'_' => EscapeState::String {
                        osc: byte == b']',
                        escaped: false,
                    },
                    0x20..=0x2f => EscapeState::Intermediate,
                    0x1b => EscapeState::Escape,
                    _ => EscapeState::Ground,
                })
            }
            EscapeState::Intermediate => {
                if (0x30..=0x7e).contains(&byte) {
                    next = Some(EscapeState::Ground);
                }
            }
            EscapeState::Csi { parameters, valid } => {
                if (0x40..=0x7e).contains(&byte) {
                    if byte == b'm' && *valid {
                        apply_sgr(&mut self.style, parameters);
                    }
                    next = Some(EscapeState::Ground);
                } else if (byte.is_ascii_digit() || byte == b';') && parameters.len() < 64 {
                    parameters.push(char::from(byte));
                } else {
                    *valid = false;
                }
            }
            EscapeState::String { osc, escaped } => {
                if byte == 0x9c || (*osc && byte == 0x07) || (*escaped && byte == b'\\') {
                    next = Some(EscapeState::Ground);
                } else {
                    *escaped = byte == 0x1b;
                }
            }
        }
        if let Some(next) = next {
            self.state = next;
        }
    }
}

fn apply_sgr(style: &mut LogStyle, parameters: &str) {
    let values: Option<Vec<u16>> = parameters
        .split(';')
        .map(|value| {
            if value.is_empty() {
                Some(0)
            } else {
                value.parse().ok()
            }
        })
        .collect();
    let Some(values) = values else {
        return;
    };
    let mut index = 0;
    while let Some(value) = values.get(index) {
        match value {
            0 => *style = LogStyle::default(),
            1 => style.bold = true,
            4 => style.underline = true,
            22 => style.bold = false,
            24 => style.underline = false,
            30..=37 => style.foreground = Some((*value - 30) as u8),
            90..=97 => style.foreground = Some((*value - 90 + 8) as u8),
            39 => style.foreground = None,
            38 | 48 | 58 => match values.get(index + 1) {
                Some(2) => index += 4,
                Some(5) => index += 2,
                _ => return,
            },
            _ => {}
        }
        index += 1;
    }
}

pub(super) fn normalize(bytes: &[u8]) -> NormalizedText {
    let mut text = NormalizedText {
        original_bytes: bytes.len() as u64,
        ..Default::default()
    };
    if bytes.len() > MAX_NORMALIZED_BYTES {
        text.truncated = true;
    } else {
        let mut decoder = TerminalDecoder::default();
        for byte in bytes {
            decoder.feed(*byte, &mut |character, style| text.push(character, style));
        }
        decoder.finish(&mut |character, style| text.push(character, style));
        text.controls_removed = decoder.controls_removed;
    }
    text.finish_omitted();
    text
}
