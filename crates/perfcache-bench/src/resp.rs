//! A minimal pipelined RESP2 client for GET, SET and INFO against Redis, Valkey
//! and Dragonfly. Replies arrive in request order, so each one answers the oldest
//! request still waiting.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};

use crate::target::BoxError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    Nil,
    Simple(String),
    Integer(i64),
    Bulk(Vec<u8>),
    Array(Vec<Self>),
}

type Waiter = oneshot::Sender<Result<Reply, String>>;

#[derive(Clone)]
pub(crate) struct Resp {
    requests: mpsc::UnboundedSender<(Vec<u8>, Waiter)>,
}

impl Resp {
    pub(crate) async fn connect(addr: &str) -> Result<Self, BoxError> {
        let stream = TcpStream::connect(addr).await?;
        stream.set_nodelay(true)?;
        let (mut reader, mut writer) = stream.into_split();
        let (requests, mut queue) = mpsc::unbounded_channel::<(Vec<u8>, Waiter)>();
        let pending: Arc<Mutex<VecDeque<Waiter>>> = Arc::default();
        let waiting = pending.clone();
        tokio::spawn(async move {
            let mut buffer = Vec::new();
            while let Some((bytes, waiter)) = queue.recv().await {
                waiting.lock().expect("pending lock").push_back(waiter);
                buffer.extend_from_slice(&bytes);
                while buffer.len() < 64 * 1024 {
                    let Ok((bytes, waiter)) = queue.try_recv() else {
                        break;
                    };
                    waiting.lock().expect("pending lock").push_back(waiter);
                    buffer.extend_from_slice(&bytes);
                }
                if writer.write_all(&buffer).await.is_err() {
                    return;
                }
                buffer.clear();
            }
        });
        tokio::spawn(async move {
            let mut buffer = Vec::with_capacity(64 * 1024);
            loop {
                loop {
                    match parse(&buffer) {
                        Ok(Some((reply, used))) => {
                            buffer.drain(..used);
                            let waiter = pending.lock().expect("pending lock").pop_front();
                            if let Some(waiter) = waiter {
                                let _ = waiter.send(reply);
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            for waiter in pending.lock().expect("pending lock").drain(..) {
                                let _ = waiter.send(Err(e.clone()));
                            }
                            return;
                        }
                    }
                }
                buffer.reserve(64 * 1024);
                match reader.read_buf(&mut buffer).await {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
            }
        });
        Ok(Self { requests })
    }

    /// Sends one command and waits for its reply. A server error is an `Err`.
    pub(crate) async fn command(&self, args: &[&[u8]]) -> Result<Reply, BoxError> {
        let (waiter, reply) = oneshot::channel();
        self.requests
            .send((encode(args), waiter))
            .map_err(|_| "connection closed")?;
        Ok(reply.await.map_err(|_| "connection closed")??)
    }
}

fn encode(args: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", args.len()).into_bytes();
    for arg in args {
        out.extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Parses one reply. `Ok(None)` means more bytes are needed. A server error reply
/// parses as `Ok(Some(Err(..)))`.
#[allow(clippy::type_complexity)]
fn parse(input: &[u8]) -> Result<Option<(Result<Reply, String>, usize)>, String> {
    let Some(end) = input.windows(2).position(|w| w == b"\r\n") else {
        return Ok(None);
    };
    let line = std::str::from_utf8(&input[1..end]).map_err(|_| "reply line is not UTF-8")?;
    let after = end + 2;
    let number = || {
        line.parse::<i64>()
            .map_err(|_| format!("bad number {line:?}"))
    };
    match input.first() {
        Some(b'+') => Ok(Some((Ok(Reply::Simple(line.to_owned())), after))),
        Some(b'-') => Ok(Some((Err(line.to_owned()), after))),
        Some(b':') => Ok(Some((Ok(Reply::Integer(number()?)), after))),
        Some(b'$') => {
            // A negative length is RESP's nil.
            let Ok(len) = usize::try_from(number()?) else {
                return Ok(Some((Ok(Reply::Nil), after)));
            };
            if input.len() < after + len + 2 {
                return Ok(None);
            }
            Ok(Some((
                Ok(Reply::Bulk(input[after..after + len].to_vec())),
                after + len + 2,
            )))
        }
        Some(b'*') => {
            let count = number()?;
            if count < 0 {
                return Ok(Some((Ok(Reply::Nil), after)));
            }
            let mut items = Vec::new();
            let mut used = after;
            for _ in 0..count {
                let Some((item, n)) = parse(&input[used..])? else {
                    return Ok(None);
                };
                items.push(item?);
                used += n;
            }
            Ok(Some((Ok(Reply::Array(items)), used)))
        }
        Some(other) => Err(format!("unknown reply type {:?}", char::from(*other))),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_commands_as_bulk_arrays() {
        assert_eq!(encode(&[b"GET", b"k"]), b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n");
    }

    #[test]
    fn parses_every_reply_type_and_waits_for_more() {
        assert_eq!(
            parse(b"+OK\r\n"),
            Ok(Some((Ok(Reply::Simple("OK".into())), 5)))
        );
        assert_eq!(parse(b"$-1\r\n"), Ok(Some((Ok(Reply::Nil), 5))));
        assert_eq!(
            parse(b"$3\r\nabc\r\n"),
            Ok(Some((Ok(Reply::Bulk(b"abc".to_vec())), 9)))
        );
        assert_eq!(parse(b"$3\r\nab"), Ok(None));
        assert_eq!(parse(b":42\r\n"), Ok(Some((Ok(Reply::Integer(42)), 5))));
        assert_eq!(
            parse(b"-ERR nope\r\n"),
            Ok(Some((Err("ERR nope".into()), 11)))
        );
        assert_eq!(
            parse(b"*2\r\n:1\r\n$1\r\nx\r\n"),
            Ok(Some((
                Ok(Reply::Array(vec![
                    Reply::Integer(1),
                    Reply::Bulk(b"x".to_vec())
                ])),
                15
            )))
        );
        assert_eq!(parse(b"*2\r\n:1\r\n"), Ok(None));
        assert!(parse(b"?\r\n").is_err());
    }
}
