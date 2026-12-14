//! The perfcache wire protocol: little-endian, length-prefixed frames over TCP.
//!
//! ```text
//! u32 length | u8 opcode | u8 flags | u32 request_id | payload
//! ```
//!
//! `length` counts every byte after itself. `flags` must be 0 in version 1. Every
//! reply carries the request id it answers, so clients can pipeline. Decoding is
//! strict: a frame decodes only if encoding the result gives back the same bytes.

use std::fmt;

/// The protocol version this build speaks.
pub const PROTOCOL_VERSION: u16 = 1;
/// Every protocol version this build accepts.
pub const SUPPORTED_VERSIONS: &[u16] = &[PROTOCOL_VERSION];
/// Default limit on `length`.
pub const DEFAULT_MAX_FRAME: u32 = 8 << 20;
/// Longest key, in bytes.
pub const MAX_KEY_LEN: usize = u16::MAX as usize;
/// Bytes before the payload, including the length field.
pub const HEADER_LEN: usize = 10;

const LENGTH_FIELD: usize = 4;
#[expect(clippy::cast_possible_truncation, reason = "a header of a few bytes")]
const MIN_LENGTH: u32 = (HEADER_LEN - LENGTH_FIELD) as u32;

mod opcode {
    pub(super) const HELLO: u8 = 0x01;
    pub(super) const GET: u8 = 0x02;
    pub(super) const SET: u8 = 0x03;
    pub(super) const DEL: u8 = 0x04;
    pub(super) const PING: u8 = 0x05;
    pub(super) const WELCOME: u8 = 0x80;
    pub(super) const REPLY: u8 = 0x81;
    pub(super) const ERROR: u8 = 0x82;
    pub(super) const INVALIDATE: u8 = 0x83;
    pub(super) const RESET: u8 = 0x84;
}

/// One protocol message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// Client, first frame: the protocol version and whether to receive invalidations.
    Hello {
        /// Requested protocol version.
        version: u16,
        /// Whether the server should push invalidations to this connection.
        wants_invalidations: bool,
    },
    /// Client: read a key.
    Get {
        /// The key.
        key: Vec<u8>,
    },
    /// Client: write a key.
    Set {
        /// The key.
        key: Vec<u8>,
        /// The value.
        value: Vec<u8>,
        /// Time to live in milliseconds. 0 means no expiry.
        ttl_ms: u64,
    },
    /// Client: delete a key.
    Del {
        /// The key.
        key: Vec<u8>,
    },
    /// Client: check the connection.
    Ping,
    /// Server reply to `Hello`.
    Welcome(Welcome),
    /// Server reply to `Get`, `Set`, `Del` or `Ping`.
    Reply(Reply),
    /// Server: a request failed.
    Error {
        /// What went wrong.
        code: ErrorCode,
        /// A human-readable explanation.
        message: String,
    },
    /// Server push: these keys changed. Request id 0.
    Invalidate {
        /// Each key with the version that replaced it.
        entries: Vec<(Vec<u8>, u64)>,
    },
    /// Server push: invalidations were dropped, so clear every cached key. Request id 0.
    Reset,
}

/// The handshake reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    /// Protocol versions the server accepts.
    pub versions: Vec<u16>,
    /// The server's limit on frame length.
    pub max_frame: u32,
    /// The server's limit on value size.
    pub max_value: u32,
    /// Random id that changes on every server start.
    pub run_id: u64,
}

/// The result of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// Whether the key existed.
    pub status: Status,
    /// The entry's version: the stored version for `Get`, the new one for `Set`
    /// and `Del`, 0 when nothing was found.
    pub version: u64,
    /// Remaining time to live in milliseconds, 0 for no expiry.
    pub ttl_ms: u64,
    /// The value, for a successful `Get`. Empty otherwise.
    pub value: Vec<u8>,
}

/// Whether a key was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The request succeeded and the key existed or was written.
    Ok,
    /// The key did not exist.
    NotFound,
}

/// Error codes in `Error` frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ErrorCode(pub u16);

impl ErrorCode {
    /// The handshake asked for a version the server does not speak.
    pub const UNSUPPORTED_VERSION: Self = Self(1);
    /// A value is larger than the server's maximum value size.
    pub const VALUE_TOO_LARGE: Self = Self(2);
    /// The request is not valid, for example a frame only servers send.
    pub const BAD_REQUEST: Self = Self(3);
    /// The first frame was not `Hello`.
    pub const HANDSHAKE_REQUIRED: Self = Self(4);
    /// The server is shutting down and accepts no new requests.
    pub const SHUTTING_DOWN: Self = Self(5);
    /// The server has as many connections as it accepts.
    pub const TOO_MANY_CONNECTIONS: Self = Self(6);
}

/// Why bytes could not be decoded. The connection should be closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// `length` is above the limit.
    TooLarge {
        /// The declared length.
        length: u32,
        /// The limit.
        max: u32,
    },
    /// `length` is too small to hold the header.
    TooShort(u32),
    /// The opcode is not defined.
    UnknownOpcode(u8),
    /// The payload does not match the opcode.
    Malformed {
        /// The frame's opcode.
        opcode: u8,
        /// What is wrong.
        reason: &'static str,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { length, max } => {
                write!(f, "frame length {length} exceeds the limit of {max}")
            }
            Self::TooShort(length) => write!(f, "frame length {length} is shorter than the header"),
            Self::UnknownOpcode(op) => write!(f, "unknown opcode {op:#04x}"),
            Self::Malformed { opcode, reason } => {
                write!(f, "malformed frame {opcode:#04x}: {reason}")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// Why a frame could not be encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// A key is longer than [`MAX_KEY_LEN`].
    KeyTooLong(usize),
    /// The frame would not fit the 32-bit length field.
    TooLarge(usize),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyTooLong(len) => write!(f, "key of {len} bytes exceeds {MAX_KEY_LEN}"),
            Self::TooLarge(len) => write!(f, "frame payload of {len} bytes does not fit"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// Returns the total length of the frame at the start of `bytes`, once its length
/// field has arrived.
#[must_use]
pub fn declared_len(bytes: &[u8]) -> Option<usize> {
    let field: [u8; LENGTH_FIELD] = bytes.get(..LENGTH_FIELD)?.try_into().ok()?;
    Some(u32::from_le_bytes(field) as usize + LENGTH_FIELD)
}

/// A frame's kind, from its opcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    /// `HELLO`, from a client.
    Hello,
    /// `GET`, from a client.
    Get,
    /// `SET`, from a client.
    Set,
    /// `DEL`, from a client.
    Del,
    /// `PING`, from a client.
    Ping,
    /// `WELCOME`, from a server.
    Welcome,
    /// `REPLY`, from a server.
    Reply,
    /// `ERROR`, from a server.
    Error,
    /// `INVALIDATE`, from a server.
    Invalidate,
    /// `RESET`, from a server.
    Reset,
}

impl Opcode {
    fn of(byte: u8) -> Option<Self> {
        Some(match byte {
            opcode::HELLO => Self::Hello,
            opcode::GET => Self::Get,
            opcode::SET => Self::Set,
            opcode::DEL => Self::Del,
            opcode::PING => Self::Ping,
            opcode::WELCOME => Self::Welcome,
            opcode::REPLY => Self::Reply,
            opcode::ERROR => Self::Error,
            opcode::INVALIDATE => Self::Invalidate,
            opcode::RESET => Self::Reset,
            _ => return None,
        })
    }

    /// The frame's name, such as `HELLO`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hello => "HELLO",
            Self::Get => "GET",
            Self::Set => "SET",
            Self::Del => "DEL",
            Self::Ping => "PING",
            Self::Welcome => "WELCOME",
            Self::Reply => "REPLY",
            Self::Error => "ERROR",
            Self::Invalidate => "INVALIDATE",
            Self::Reset => "RESET",
        }
    }

    /// Whether clients send this frame.
    #[must_use]
    pub const fn from_client(self) -> bool {
        matches!(
            self,
            Self::Hello | Self::Get | Self::Set | Self::Del | Self::Ping
        )
    }
}

/// The start of a frame, read before the rest has arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// The frame's kind, `None` for an unknown opcode.
    pub opcode: Option<Opcode>,
    /// The request id.
    pub request_id: u32,
}

/// Reads the header of the frame at the start of `bytes` once its first
/// [`HEADER_LEN`] bytes have arrived, so a server can refuse a frame it must
/// never receive without waiting for the rest.
#[must_use]
pub fn peek_header(bytes: &[u8]) -> Option<Header> {
    let header = bytes.get(..HEADER_LEN)?;
    Some(Header {
        opcode: Opcode::of(header[LENGTH_FIELD]),
        request_id: u32::from_le_bytes(header[6..HEADER_LEN].try_into().ok()?),
    })
}

/// The header of a `SET` frame, read before the frame is decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetHeader {
    /// The frame's total length, including the length field.
    pub len: usize,
    /// The flags byte, which must be 0 in version 1.
    pub flags: u8,
    /// The request id.
    pub request_id: u32,
    /// The length of the value.
    pub value_len: usize,
}

impl SetHeader {
    /// Whether [`decode`] accepts the frame's length under `max_frame`, which
    /// limits the length field's value, not the field itself.
    #[must_use]
    pub fn fits(&self, max_frame: u32) -> bool {
        self.len - LENGTH_FIELD <= max_frame as usize
    }
}

/// Reads the header of a `SET` frame at the start of `bytes` once its key length
/// has arrived, so a server can refuse an oversized value without decoding it.
/// Returns `None` for other frames and for a header too short to hold the key.
#[must_use]
pub fn peek_set(bytes: &[u8]) -> Option<SetHeader> {
    if *bytes.get(LENGTH_FIELD)? != opcode::SET {
        return None;
    }
    let len = declared_len(bytes)?;
    let flags = *bytes.get(LENGTH_FIELD + 1)?;
    let request_id = u32::from_le_bytes(bytes.get(6..HEADER_LEN)?.try_into().ok()?);
    let key_len = u16::from_le_bytes(
        bytes
            .get(HEADER_LEN + 8..HEADER_LEN + 10)?
            .try_into()
            .ok()?,
    );
    let value_len = len.checked_sub(HEADER_LEN + 10 + usize::from(key_len))?;
    Some(SetHeader {
        len,
        flags,
        request_id,
        value_len,
    })
}

/// Bytes of a `REPLY` frame that carries `value_len` bytes of value.
#[must_use]
pub const fn reply_len(value_len: usize) -> usize {
    HEADER_LEN + REPLY_FIELDS + value_len
}

/// Appends a `REPLY` frame without building a [`Reply`], so a stored value is
/// copied once. It encodes exactly as [`encode`] does. On error `out` is unchanged.
///
/// # Errors
///
/// Fails if the frame exceeds 4 GiB.
pub fn encode_reply(
    request_id: u32,
    status: Status,
    version: u64,
    ttl_ms: u64,
    value: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), EncodeError> {
    let body = reply_len(value.len()) - LENGTH_FIELD;
    let length = u32::try_from(body).map_err(|_| EncodeError::TooLarge(body))?;
    out.reserve(LENGTH_FIELD + body);
    out.extend_from_slice(&length.to_le_bytes());
    out.push(opcode::REPLY);
    out.push(0);
    out.extend_from_slice(&request_id.to_le_bytes());
    put_reply_fields(out, status, version, ttl_ms);
    out.extend_from_slice(value);
    Ok(())
}

/// Appends one encoded frame to `out`. On error `out` is unchanged.
///
/// # Errors
///
/// Fails if a key is longer than [`MAX_KEY_LEN`] or the frame exceeds 4 GiB.
pub fn encode(request_id: u32, frame: &Frame, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    let start = out.len();
    let result = encode_into(request_id, frame, out);
    if result.is_err() {
        out.truncate(start);
    }
    result
}

fn encode_into(request_id: u32, frame: &Frame, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    let start = out.len();
    out.extend_from_slice(&[0; LENGTH_FIELD]);
    out.push(opcode_of(frame));
    out.push(0);
    out.extend_from_slice(&request_id.to_le_bytes());
    match frame {
        Frame::Hello {
            version,
            wants_invalidations,
        } => {
            out.extend_from_slice(&version.to_le_bytes());
            out.push(u8::from(*wants_invalidations));
        }
        Frame::Get { key } | Frame::Del { key } => {
            check_key(key)?;
            out.extend_from_slice(key);
        }
        Frame::Set { key, value, ttl_ms } => {
            out.extend_from_slice(&ttl_ms.to_le_bytes());
            put_key(out, key)?;
            out.extend_from_slice(value);
        }
        Frame::Ping | Frame::Reset => {}
        Frame::Welcome(w) => {
            let count = u8::try_from(w.versions.len())
                .map_err(|_| EncodeError::TooLarge(w.versions.len()))?;
            out.push(count);
            for v in &w.versions {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&w.max_frame.to_le_bytes());
            out.extend_from_slice(&w.max_value.to_le_bytes());
            out.extend_from_slice(&w.run_id.to_le_bytes());
        }
        Frame::Reply(r) => {
            put_reply_fields(out, r.status, r.version, r.ttl_ms);
            out.extend_from_slice(&r.value);
        }
        Frame::Error { code, message } => {
            out.extend_from_slice(&code.0.to_le_bytes());
            out.extend_from_slice(message.as_bytes());
        }
        Frame::Invalidate { entries } => {
            let count =
                u32::try_from(entries.len()).map_err(|_| EncodeError::TooLarge(entries.len()))?;
            out.extend_from_slice(&count.to_le_bytes());
            for (key, version) in entries {
                put_key(out, key)?;
                out.extend_from_slice(&version.to_le_bytes());
            }
        }
    }
    let body = out.len() - start - LENGTH_FIELD;
    let length = u32::try_from(body).map_err(|_| EncodeError::TooLarge(body))?;
    out[start..start + LENGTH_FIELD].copy_from_slice(&length.to_le_bytes());
    Ok(())
}

/// Bytes of a reply's status, version and TTL.
const REPLY_FIELDS: usize = 1 + 8 + 8;

fn put_reply_fields(out: &mut Vec<u8>, status: Status, version: u64, ttl_ms: u64) {
    out.push(match status {
        Status::Ok => 0,
        Status::NotFound => 1,
    });
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&ttl_ms.to_le_bytes());
}

fn opcode_of(frame: &Frame) -> u8 {
    match frame {
        Frame::Hello { .. } => opcode::HELLO,
        Frame::Get { .. } => opcode::GET,
        Frame::Set { .. } => opcode::SET,
        Frame::Del { .. } => opcode::DEL,
        Frame::Ping => opcode::PING,
        Frame::Welcome(_) => opcode::WELCOME,
        Frame::Reply(_) => opcode::REPLY,
        Frame::Error { .. } => opcode::ERROR,
        Frame::Invalidate { .. } => opcode::INVALIDATE,
        Frame::Reset => opcode::RESET,
    }
}

fn check_key(key: &[u8]) -> Result<(), EncodeError> {
    if key.len() > MAX_KEY_LEN {
        return Err(EncodeError::KeyTooLong(key.len()));
    }
    Ok(())
}

fn put_key(out: &mut Vec<u8>, key: &[u8]) -> Result<(), EncodeError> {
    check_key(key)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "check_key bounds the length to u16"
    )]
    out.extend_from_slice(&(key.len() as u16).to_le_bytes());
    out.extend_from_slice(key);
    Ok(())
}

/// A decoded frame with its request id and encoded length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The request id from the header.
    pub request_id: u32,
    /// The frame.
    pub frame: Frame,
    /// Bytes consumed from the input, header included.
    pub len: usize,
}

/// Decodes the first frame in `input`.
///
/// Returns `Ok(None)` if `input` holds only part of a frame. A declared length
/// above `max_frame` fails at once, before the rest arrives.
///
/// # Errors
///
/// Fails on an oversized or undersized length, an unknown opcode or a payload
/// that does not match its opcode.
pub fn decode(input: &[u8], max_frame: u32) -> Result<Option<Decoded>, DecodeError> {
    let Some(length) = input.get(..LENGTH_FIELD) else {
        return Ok(None);
    };
    let length = u32::from_le_bytes(length.try_into().unwrap_or_default());
    if length > max_frame {
        return Err(DecodeError::TooLarge {
            length,
            max: max_frame,
        });
    }
    if length < MIN_LENGTH {
        return Err(DecodeError::TooShort(length));
    }
    let total = LENGTH_FIELD + length as usize;
    let Some(frame) = input.get(LENGTH_FIELD..total) else {
        return Ok(None);
    };
    let op = frame[0];
    let mut r = Reader { op, bytes: frame };
    r.take(1)?;
    if r.u8()? != 0 {
        return Err(r.malformed("flags must be 0"));
    }
    let request_id = r.u32()?;
    let frame = payload(op, &mut r)?;
    Ok(Some(Decoded {
        request_id,
        frame,
        len: total,
    }))
}

/// Decodes the payload of a frame with opcode `op`, after its header.
fn payload(op: u8, r: &mut Reader<'_>) -> Result<Frame, DecodeError> {
    Ok(match op {
        opcode::HELLO => {
            let version = r.u16()?;
            let wants_invalidations = r.bool()?;
            r.end()?;
            Frame::Hello {
                version,
                wants_invalidations,
            }
        }
        opcode::GET => Frame::Get { key: r.rest_key()? },
        opcode::DEL => Frame::Del { key: r.rest_key()? },
        opcode::SET => {
            let ttl_ms = r.u64()?;
            let key = r.key()?;
            Frame::Set {
                key,
                value: r.rest().to_vec(),
                ttl_ms,
            }
        }
        opcode::PING => {
            r.end()?;
            Frame::Ping
        }
        opcode::RESET => {
            r.end()?;
            Frame::Reset
        }
        opcode::WELCOME => {
            let count = r.u8()?;
            let versions = (0..count).map(|_| r.u16()).collect::<Result<_, _>>()?;
            let max_frame = r.u32()?;
            let max_value = r.u32()?;
            let run_id = r.u64()?;
            r.end()?;
            Frame::Welcome(Welcome {
                versions,
                max_frame,
                max_value,
                run_id,
            })
        }
        opcode::REPLY => {
            let status = match r.u8()? {
                0 => Status::Ok,
                1 => Status::NotFound,
                _ => return Err(r.malformed("unknown status")),
            };
            let version = r.u64()?;
            let ttl_ms = r.u64()?;
            Frame::Reply(Reply {
                status,
                version,
                ttl_ms,
                value: r.rest().to_vec(),
            })
        }
        opcode::ERROR => {
            let code = ErrorCode(r.u16()?);
            let message = String::from_utf8(r.rest().to_vec())
                .map_err(|_| r.malformed("message is not UTF-8"))?;
            Frame::Error { code, message }
        }
        opcode::INVALIDATE => {
            let count = r.u32()?;
            // Each entry takes at least 10 bytes, which bounds the allocation.
            let mut entries = Vec::with_capacity((count as usize).min(r.bytes.len() / 10));
            for _ in 0..count {
                let key = r.key()?;
                entries.push((key, r.u64()?));
            }
            r.end()?;
            Frame::Invalidate { entries }
        }
        other => return Err(DecodeError::UnknownOpcode(other)),
    })
}

struct Reader<'a> {
    op: u8,
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn malformed(&self, reason: &'static str) -> DecodeError {
        DecodeError::Malformed {
            opcode: self.op,
            reason,
        }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.bytes.len() < n {
            return Err(self.malformed("payload too short"));
        }
        let (head, tail) = self.bytes.split_at(n);
        self.bytes = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let bytes = self.take(N)?;
        let mut array = [0; N];
        array.copy_from_slice(bytes);
        Ok(array)
    }

    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, DecodeError> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, DecodeError> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, DecodeError> {
        self.array().map(u64::from_le_bytes)
    }

    fn bool(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(self.malformed("boolean must be 0 or 1")),
        }
    }

    fn key(&mut self) -> Result<Vec<u8>, DecodeError> {
        let len = self.u16()?;
        Ok(self.take(usize::from(len))?.to_vec())
    }

    fn rest_key(&mut self) -> Result<Vec<u8>, DecodeError> {
        if self.bytes.len() > MAX_KEY_LEN {
            return Err(self.malformed("key too long"));
        }
        Ok(self.rest().to_vec())
    }

    fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.bytes)
    }

    fn end(&self) -> Result<(), DecodeError> {
        if self.bytes.is_empty() {
            Ok(())
        } else {
            Err(self.malformed("trailing bytes"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(request_id: u32, frame: &Frame) -> Vec<u8> {
        let mut out = Vec::new();
        encode(request_id, frame, &mut out).unwrap();
        out
    }

    #[test]
    fn reply_encoding_without_a_reply_matches_encode() {
        for (status, value) in [(Status::Ok, &b"value"[..]), (Status::NotFound, &b""[..])] {
            let reply = Frame::Reply(Reply {
                status,
                version: 7,
                ttl_ms: 9,
                value: value.to_vec(),
            });
            let mut direct = vec![1, 2];
            encode_reply(42, status, 7, 9, value, &mut direct).unwrap();
            assert_eq!(direct[2..], encoded(42, &reply)[..]);
            assert_eq!(reply_len(value.len()), direct.len() - 2);
            assert_eq!(declared_len(&direct[2..]), Some(direct.len() - 2));
        }
        assert_eq!(declared_len(&[1, 0, 0]), None);
    }

    #[test]
    fn frame_headers_are_read_before_the_frame_arrives() {
        let get = encoded(5, &Frame::Get { key: b"k".to_vec() });
        let header = peek_header(&get[..HEADER_LEN]).unwrap();
        assert_eq!((header.opcode, header.request_id), (Some(Opcode::Get), 5));
        assert!(Opcode::Get.from_client() && !Opcode::Reply.from_client());
        assert_eq!(peek_header(&get[..HEADER_LEN - 1]), None);
        let mut unknown = get;
        unknown[LENGTH_FIELD] = 0x7e;
        assert_eq!(peek_header(&unknown).unwrap().opcode, None);
        for (frame, op) in [
            (Frame::Ping, Opcode::Ping),
            (Frame::Reset, Opcode::Reset),
            (
                Frame::Hello {
                    version: 1,
                    wants_invalidations: true,
                },
                Opcode::Hello,
            ),
        ] {
            assert_eq!(peek_header(&encoded(1, &frame)).unwrap().opcode, Some(op));
            assert_eq!(opcode_of(&frame), op_byte(op));
        }
    }

    fn op_byte(op: Opcode) -> u8 {
        (0..=u8::MAX).find(|b| Opcode::of(*b) == Some(op)).unwrap()
    }

    #[test]
    fn set_header_is_read_without_decoding() {
        let set = encoded(
            9,
            &Frame::Set {
                key: b"key".to_vec(),
                value: vec![7; 100],
                ttl_ms: 5,
            },
        );
        let header = SetHeader {
            len: set.len(),
            flags: 0,
            request_id: 9,
            value_len: 100,
        };
        assert!(header.fits(u32::try_from(set.len()).unwrap() - 4));
        assert!(!header.fits(u32::try_from(set.len()).unwrap() - 5));
        assert_eq!(peek_set(&set), Some(header));
        assert_eq!(peek_set(&set[..HEADER_LEN + 10]), Some(header));
        assert_eq!(peek_set(&set[..HEADER_LEN + 9]), None);
        assert_eq!(peek_set(&encoded(1, &Frame::Ping)), None);
    }

    #[test]
    fn get_has_the_documented_layout() {
        let bytes = encoded(
            7,
            &Frame::Get {
                key: b"ab".to_vec(),
            },
        );
        assert_eq!(bytes, [8, 0, 0, 0, 0x02, 0, 7, 0, 0, 0, b'a', b'b']);
    }

    #[test]
    fn partial_input_needs_more_bytes() {
        let bytes = encoded(1, &Frame::Ping);
        for end in 0..bytes.len() {
            assert_eq!(
                decode(&bytes[..end], DEFAULT_MAX_FRAME),
                Ok(None),
                "prefix of {end} bytes"
            );
        }
        assert_eq!(
            decode(&bytes, DEFAULT_MAX_FRAME).unwrap().unwrap().len,
            bytes.len()
        );
    }

    #[test]
    fn oversized_length_fails_before_the_body_arrives() {
        let header = 9_000_000u32.to_le_bytes();
        assert_eq!(
            decode(&header, DEFAULT_MAX_FRAME),
            Err(DecodeError::TooLarge {
                length: 9_000_000,
                max: DEFAULT_MAX_FRAME
            })
        );
    }

    #[test]
    fn rejects_unknown_opcodes_flags_and_trailing_bytes() {
        let mut bytes = encoded(1, &Frame::Ping);
        bytes[4] = 0x7F;
        assert_eq!(
            decode(&bytes, DEFAULT_MAX_FRAME),
            Err(DecodeError::UnknownOpcode(0x7F))
        );
        let mut bytes = encoded(1, &Frame::Ping);
        bytes[5] = 1;
        assert!(matches!(
            decode(&bytes, DEFAULT_MAX_FRAME),
            Err(DecodeError::Malformed { .. })
        ));
        let mut bytes = encoded(1, &Frame::Ping);
        bytes.push(0);
        bytes[0] += 1;
        assert!(matches!(
            decode(&bytes, DEFAULT_MAX_FRAME),
            Err(DecodeError::Malformed { .. })
        ));
        assert_eq!(
            decode(&[2, 0, 0, 0, 1, 0], DEFAULT_MAX_FRAME),
            Err(DecodeError::TooShort(2))
        );
    }

    #[test]
    fn long_keys_are_refused_without_writing() {
        let mut out = vec![1, 2, 3];
        let key = vec![0; MAX_KEY_LEN + 1];
        assert_eq!(
            encode(1, &Frame::Get { key }, &mut out),
            Err(EncodeError::KeyTooLong(MAX_KEY_LEN + 1))
        );
        assert_eq!(out, [1, 2, 3]);
    }

    #[test]
    fn huge_invalidate_count_does_not_preallocate() {
        let mut bytes = vec![10, 0, 0, 0, 0x83, 0, 0, 0, 0, 0];
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            decode(&bytes, DEFAULT_MAX_FRAME),
            Err(DecodeError::Malformed { .. })
        ));
    }
}
