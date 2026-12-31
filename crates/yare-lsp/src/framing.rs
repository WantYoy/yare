use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Encodes a JSON-RPC 2.0 payload with standard LSP `Content-Length` framing.
pub fn encode_lsp_message(payload: &Value) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(payload).context("failed to serialize LSP JSON-RPC payload")?;
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = Vec::with_capacity(header.len() + body.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Incremental LSP `Content-Length` stream decoder handling arbitrary chunk boundaries.
#[derive(Default)]
pub struct LspFrameDecoder {
    buf: Vec<u8>,
}

impl LspFrameDecoder {
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Pops the next complete JSON-RPC message if enough bytes have arrived.
    pub fn next_message(&mut self) -> Result<Option<Value>> {
        let Some((header_end, sep_len)) = find_header_end(&self.buf) else {
            return Ok(None);
        };

        let header_str = std::str::from_utf8(&self.buf[..header_end])
            .context("LSP frame header is not valid UTF-8")?;

        let mut content_length: Option<usize> = None;
        for line in header_str.lines() {
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("Content-Length")
            {
                let len = v
                    .trim()
                    .parse::<usize>()
                    .with_context(|| format!("invalid LSP Content-Length `{v}`"))?;
                content_length = Some(len);
            }
        }

        let Some(len) = content_length else {
            // Discard malformed header block so decoder can resync
            self.buf.drain(..header_end + sep_len);
            bail!("LSP header missing Content-Length");
        };

        let body_start = header_end + sep_len;
        let total = body_start + len;
        if self.buf.len() < total {
            return Ok(None);
        }

        let val: Value = serde_json::from_slice(&self.buf[body_start..total])
            .context("failed to parse LSP JSON-RPC body")?;
        self.buf.drain(..total);
        Ok(Some(val))
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, 4));
    }
    if let Some(pos) = buf.windows(2).position(|w| w == b"\n\n") {
        return Some((pos, 2));
    }
    None
}
