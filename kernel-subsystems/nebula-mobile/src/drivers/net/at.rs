//! AT commands: sending one, and classifying the modem's reply lines.

use super::SerialPort;
use crate::error::{KernelError, Result};

pub const MAX_LINE: usize = 256;

#[derive(Debug, PartialEq, Eq)]
pub enum Response<'a> {
    Ok,
    Error,
    /// `+CME ERROR: n` or `+CMS ERROR: n`.
    DeviceError(u32),
    /// Information text or an unsolicited result code.
    Line(&'a str),
}

pub fn classify(line: &str) -> Response<'_> {
    match line {
        "OK" => Response::Ok,
        "ERROR" | "NO CARRIER" => Response::Error,
        _ => line
            .strip_prefix("+CME ERROR:")
            .or_else(|| line.strip_prefix("+CMS ERROR:"))
            .map(|code| {
                code.trim()
                    .parse()
                    .map_or(Response::Error, Response::DeviceError)
            })
            .unwrap_or(Response::Line(line)),
    }
}

/// Splits a byte stream into non-empty lines. Over-long lines are discarded whole.
pub struct LineBuffer {
    buf: [u8; MAX_LINE],
    len: usize,
    overflowed: bool,
}

impl LineBuffer {
    pub const fn new() -> Self {
        LineBuffer {
            buf: [0; MAX_LINE],
            len: 0,
            overflowed: false,
        }
    }

    /// Add one byte; returns a line when it completes.
    pub fn push(&mut self, byte: u8) -> Option<&str> {
        if byte != b'\r' && byte != b'\n' {
            if let Some(slot) = self.buf.get_mut(self.len) {
                *slot = byte;
                self.len += 1;
            } else {
                self.overflowed = true;
            }
            return None;
        }
        let len = core::mem::take(&mut self.len);
        if core::mem::take(&mut self.overflowed) || len == 0 {
            return None;
        }
        core::str::from_utf8(&self.buf[..len]).ok()
    }
}

impl Default for LineBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Send `command` (without the trailing return) and wait for a final result, passing other
/// lines to `info`. `polls` bounds the number of reads that find nothing.
pub fn execute<P: SerialPort>(
    port: &mut P,
    command: &str,
    polls: u32,
    mut info: impl FnMut(&str),
) -> Result<()> {
    // A control character would let a caller's data smuggle in a second command.
    if !command.starts_with("AT") || command.bytes().any(|b| !(0x20..0x7f).contains(&b)) {
        return Err(KernelError::InvalidArgument);
    }
    port.write(command.as_bytes())?;
    port.write(b"\r")?;
    let mut lines = LineBuffer::new();
    let mut idle = 0;
    // Also bound the total, so a modem that never stops talking cannot hang the caller.
    for _ in 0..polls.saturating_add(16 * 1024) {
        match port.read_byte()? {
            None => {
                idle += 1;
                if idle >= polls {
                    break;
                }
                core::hint::spin_loop();
            }
            Some(b) => match lines.push(b).map(classify) {
                Some(Response::Ok) => return Ok(()),
                Some(Response::Error | Response::DeviceError(_)) => {
                    return Err(KernelError::Io);
                }
                Some(Response::Line(l)) if l != command => info(l), // skip echo
                _ => {}
            },
        }
    }
    Err(KernelError::Timeout)
}
