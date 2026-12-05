use std::{future::Future, pin::Pin};

use crate::{
    application::ProcessOutputCapture,
    domain::{OutputStream, ProcessOutput, ProjectId, Service},
};

use super::{
    ProcessLogStore,
    redaction::Redactor,
    terminal::{MAX_NORMALIZED_BYTES, NormalizedText, TerminalDecoder},
};

#[derive(Default)]
struct StreamNormalizer {
    decoder: TerminalDecoder,
    line: NormalizedText,
    redactor: Redactor,
    discard_until_newline: bool,
}

impl StreamNormalizer {
    fn push(&mut self, bytes: &[u8], service: &Service) -> Vec<NormalizedText> {
        let mut completed = Vec::new();
        let mut batch = NormalizedText::default();
        if bytes.len() > MAX_NORMALIZED_BYTES {
            self.discard_until_newline = true;
            self.line = NormalizedText::default();
            let mut omitted = NormalizedText {
                original_bytes: bytes.len() as u64,
                truncated: true,
                ..Default::default()
            };
            omitted.finish_omitted();
            return vec![omitted];
        }
        for byte in bytes {
            self.line.original_bytes = self.line.original_bytes.saturating_add(1);
            let Self {
                decoder,
                line,
                redactor,
                discard_until_newline,
            } = self;
            decoder.feed(*byte, &mut |character, style| {
                if *discard_until_newline {
                    if character == '\n' {
                        *discard_until_newline = false;
                        *line = NormalizedText::default();
                    }
                    return;
                }
                line.push(character, style);
                if character == '\n' {
                    let mut ready = std::mem::take(line);
                    redactor.redact(&mut ready, service);
                    ready.finish_omitted();
                    if batch.content.len() + ready.content.len() > MAX_NORMALIZED_BYTES {
                        completed.push(std::mem::take(&mut batch));
                    }
                    batch.append(ready);
                }
            });
            self.line.controls_removed |= self.decoder.controls_removed;
        }
        if !batch.content.is_empty() {
            completed.push(batch);
        }
        completed
    }

    fn finish(&mut self, service: &Service) -> Option<NormalizedText> {
        let Self { decoder, line, .. } = self;
        decoder.finish(&mut |character, style| line.push(character, style));
        if self.discard_until_newline {
            return None;
        }
        let mut text = std::mem::take(&mut self.line);
        self.redactor.redact(&mut text, service);
        text.finish_omitted();
        (!text.content.is_empty()).then_some(text)
    }

    fn gap(&mut self) {
        self.decoder = TerminalDecoder::default();
        self.line = NormalizedText::default();
        self.discard_until_newline = true;
    }
}

pub(super) struct LogCapture<'a> {
    store: &'a ProcessLogStore,
    project_id: &'a ProjectId,
    service: &'a Service,
    stdout: StreamNormalizer,
    stderr: StreamNormalizer,
    lost: u64,
}

impl<'a> LogCapture<'a> {
    pub fn new(
        store: &'a ProcessLogStore,
        project_id: &'a ProjectId,
        service: &'a Service,
    ) -> Self {
        Self {
            store,
            project_id,
            service,
            stdout: StreamNormalizer::default(),
            stderr: StreamNormalizer::default(),
            lost: 0,
        }
    }

    async fn report_loss(&mut self) -> Result<(), String> {
        if self.lost == 0 {
            return Ok(());
        }
        let text = NormalizedText {
            content: format!(
                "[output lost: {} bytes dropped before capture; incomplete lines omitted]\n",
                self.lost
            ),
            truncated: true,
            ..Default::default()
        };
        self.store
            .append_normalized(self.project_id, self.service, OutputStream::Stderr, text)
            .await
            .map_err(|error| error.to_string())?;
        self.lost = 0;
        Ok(())
    }
}

impl ProcessOutputCapture for LogCapture<'_> {
    fn output_lost(&mut self, bytes: u64) {
        self.lost = self.lost.saturating_add(bytes);
        self.stdout.gap();
        self.stderr.gap();
    }

    fn persist<'a>(
        &'a mut self,
        output: &'a ProcessOutput,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.report_loss().await?;
            let stream = match output.stream {
                OutputStream::Stdout => &mut self.stdout,
                OutputStream::Stderr => &mut self.stderr,
            };
            for text in stream.push(&output.bytes, self.service) {
                self.store
                    .append_normalized(self.project_id, self.service, output.stream, text)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        })
    }

    fn finish(&mut self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            self.report_loss().await?;
            for (kind, stream) in [
                (OutputStream::Stdout, &mut self.stdout),
                (OutputStream::Stderr, &mut self.stderr),
            ] {
                if let Some(text) = stream.finish(self.service) {
                    self.store
                        .append_normalized(self.project_id, self.service, kind, text)
                        .await
                        .map_err(|error| error.to_string())?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
