//! Qualcomm QMI over QMUX framing: encoding requests and validating messages. No service
//! logic is implemented.

use crate::error::{KernelError, Result};

const IF_TYPE: u8 = 0x01;
/// The control service uses a one-byte transaction id; all others use two.
pub const SERVICE_CTL: u8 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub service: u8,
    pub client: u8,
    pub flags: u8,
    pub transaction: u16,
    pub message: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tlv<'a> {
    pub kind: u8,
    pub value: &'a [u8],
}

#[derive(Debug)]
pub struct Message<'a> {
    pub header: Header,
    tlvs: &'a [u8],
}

struct Writer<'a> {
    out: &'a mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        let end = self.len + bytes.len();
        self.out
            .get_mut(self.len..end)
            .ok_or(KernelError::NoSpace)?
            .copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// Build a QMUX frame into `out`, returning its length.
pub fn encode(header: Header, tlvs: &[Tlv], out: &mut [u8]) -> Result<usize> {
    let body: usize = tlvs.iter().map(|t| 3 + t.value.len()).sum();
    let txn = if header.service == SERVICE_CTL { 1 } else { 2 };
    if header.service == SERVICE_CTL && header.transaction > 0xff {
        return Err(KernelError::InvalidArgument);
    }
    // Everything after the interface-type byte.
    let length = u16::try_from(5 + 1 + txn + 4 + body).map_err(|_| KernelError::InvalidArgument)?;
    let mut w = Writer { out, len: 0 };
    w.put(&[IF_TYPE])?;
    w.put(&length.to_le_bytes())?;
    w.put(&[0, header.service, header.client, header.flags])?;
    w.put(&header.transaction.to_le_bytes()[..txn])?;
    w.put(&header.message.to_le_bytes())?;
    w.put(&(body as u16).to_le_bytes())?;
    for t in tlvs {
        w.put(&[t.kind])?;
        w.put(&(t.value.len() as u16).to_le_bytes())?;
        w.put(t.value)?;
    }
    Ok(w.len)
}

fn u16le(b: &[u8], at: usize) -> Result<u16> {
    match b.get(at..at + 2) {
        Some(&[lo, hi]) => Ok(u16::from_le_bytes([lo, hi])),
        _ => Err(KernelError::Protocol),
    }
}

/// Parse exactly one frame, checking every length, including each TLV.
pub fn parse(frame: &[u8]) -> Result<Message<'_>> {
    if frame.len() < 6 || frame[0] != IF_TYPE || u16le(frame, 1)? as usize != frame.len() - 1 {
        return Err(KernelError::Protocol);
    }
    let (service, client) = (frame[4], frame[5]);
    let flags = *frame.get(6).ok_or(KernelError::Protocol)?;
    let (transaction, at) = if service == SERVICE_CTL {
        (*frame.get(7).ok_or(KernelError::Protocol)? as u16, 8)
    } else {
        (u16le(frame, 7)?, 9)
    };
    let message = u16le(frame, at)?;
    let body = u16le(frame, at + 2)? as usize;
    let tlvs = frame.get(at + 4..).ok_or(KernelError::Protocol)?;
    if tlvs.len() != body {
        return Err(KernelError::Protocol);
    }
    let mut rest = tlvs;
    while !rest.is_empty() {
        let len = u16le(rest, 1)? as usize;
        rest = rest.get(3 + len..).ok_or(KernelError::Protocol)?;
    }
    Ok(Message {
        header: Header {
            service,
            client,
            flags,
            transaction,
            message,
        },
        tlvs,
    })
}

impl<'a> Message<'a> {
    pub fn tlv(&self, kind: u8) -> Option<&'a [u8]> {
        let mut rest = self.tlvs;
        while rest.len() >= 3 {
            let len = u16::from_le_bytes([rest[1], rest[2]]) as usize;
            let value = rest.get(3..3 + len)?;
            if rest[0] == kind {
                return Some(value);
            }
            rest = &rest[3 + len..];
        }
        None
    }
}
