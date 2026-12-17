use async_stream::try_stream;
use futures_util::{Stream, StreamExt};

use crate::error::LlmError;
use crate::llm::types::ChatChunk;

pub fn ndjson_stream(resp: reqwest::Response) -> impl Stream<Item = Result<ChatChunk, LlmError>> {
    try_stream! {
        let mut buf: Vec<u8> = Vec::new();
        let mut saw_done = false;
        let mut bytes = resp.bytes_stream();

        while let Some(chunk) = bytes.next().await {
            let chunk = chunk.map_err(|e| LlmError::Transport(e.to_string()))?;
            buf.extend_from_slice(&chunk);

            while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=pos).collect();
                let parsed = parse_line(&line[..line.len() - 1])?;
                if let Some(parsed) = parsed {
                    if parsed.done {
                        saw_done = true;
                    }
                    yield parsed;
                }
            }
        }

        if !buf.is_empty() {
            if let Some(parsed) = parse_line(&buf)? {
                if parsed.done {
                    saw_done = true;
                }
                yield parsed;
            }
        }

        if !saw_done {
            Err(LlmError::StreamIncomplete)?;
        }
    }
}

fn parse_line(raw: &[u8]) -> Result<Option<ChatChunk>, LlmError> {
    let text = std::str::from_utf8(raw)
        .map_err(|e| LlmError::Decode(e.to_string()))?
        .trim();
    if text.is_empty() {
        return Ok(None);
    }
    let chunk: ChatChunk =
        serde_json::from_str(text).map_err(|e| LlmError::Decode(e.to_string()))?;

    if let Some(err) = chunk.error {
        return Err(LlmError::Ollama { status: 200, detail: err });
    }
    Ok(Some(chunk))
}
