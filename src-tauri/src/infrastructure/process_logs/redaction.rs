use super::{redact_content, redact_sensitive_fields, terminal::NormalizedText};
use crate::domain::Service;

pub(super) enum Continuation {
    Value,
    Quote(u8),
}

#[derive(Default)]
pub(super) struct Redactor {
    private_key: bool,
    continuation: Option<Continuation>,
}

impl Redactor {
    pub fn redact(&mut self, text: &mut NormalizedText, service: &Service) {
        let mut result = String::new();
        for line in text.content.split_inclusive('\n') {
            let begins_key = line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----");
            let ends_key = line.contains("-----END ") && line.contains("PRIVATE KEY-----");
            let sensitive = self.private_key || begins_key || self.continuation.is_some();
            if self.private_key || begins_key {
                self.private_key = !ends_key;
            } else if let Some(continuation) = self.continuation.take() {
                match continuation {
                    Continuation::Value if line.trim().is_empty() => {
                        self.continuation = Some(Continuation::Value)
                    }
                    Continuation::Quote(quote) if !contains_unescaped_quote(line, quote) => {
                        self.continuation = Some(Continuation::Quote(quote))
                    }
                    _ => {}
                }
            } else {
                self.continuation = redact_sensitive_fields(line).1;
                if line
                    .split_whitespace()
                    .last()
                    .is_some_and(|word| word.eq_ignore_ascii_case("bearer"))
                {
                    self.continuation = Some(Continuation::Value);
                }
            }
            if sensitive {
                result.push_str("[REDACTED]");
                if line.ends_with('\n') {
                    result.push('\n');
                }
            } else {
                result.push_str(&redact_content(line, service));
            }
        }
        if result != text.content {
            text.content = result;
            text.redacted = true;
            text.styles.clear();
        }
    }
}

fn contains_unescaped_quote(line: &str, quote: u8) -> bool {
    let mut escaped = false;
    for byte in line.bytes() {
        if byte == quote && !escaped {
            return true;
        }
        escaped = byte == b'\\' && !escaped;
    }
    false
}
