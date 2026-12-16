//! Turns raw output chunks into clean log lines.

/// Longest line held back waiting for a newline; longer ones are emitted as they are.
const MAX_LINE: usize = 64 * 1024;

/// Splits a byte stream into lines as chunks arrive.
///
/// Progress bars redraw with `\r`, so only the last frame of a line is kept, and ANSI escape
/// sequences (colours, cursor movement) are removed. Feed each pipe through its own splitter so
/// partial stdout and stderr lines never mix.
#[derive(Debug, Default)]
pub struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a chunk and returns every line it completed.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &byte in chunk {
            if byte == b'\n' {
                lines.extend(clean(&std::mem::take(&mut self.pending)));
            } else {
                self.pending.push(byte);
                if self.pending.len() >= MAX_LINE {
                    lines.extend(clean(&std::mem::take(&mut self.pending)));
                }
            }
        }
        lines
    }

    /// Returns the trailing line that never got a newline.
    pub fn finish(&mut self) -> Option<String> {
        clean(&std::mem::take(&mut self.pending))
    }
}

fn clean(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let frame = text.rsplit('\r').find(|frame| !strip_ansi(frame).trim().is_empty())?;
    let line = strip_ansi(frame);
    let line = line.trim_end();
    (!line.is_empty()).then(|| line.to_owned())
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then a final byte in `@`..=`~`.
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            // OSC: runs until BEL or ST (`ESC \`).
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' {
                        break;
                    }
                    if c == '\u{1b}' {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}
