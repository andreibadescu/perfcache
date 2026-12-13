//! Property tests and a fuzz target for the wire protocol.
//!
//! The fuzz target runs on stable Rust: it feeds random bytes, and valid frames
//! with random mutations, to the decoder. Decoding must never panic, and anything
//! that decodes must encode back to exactly the bytes consumed.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]

use perfcache_core::protocol::{
    DEFAULT_MAX_FRAME, Decoded, ErrorCode, Frame, MAX_KEY_LEN, Reply, Status, Welcome, decode,
    encode,
};
use proptest::prelude::*;

fn key() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        8 => prop::collection::vec(any::<u8>(), 0..40),
        1 => Just(vec![b'k'; MAX_KEY_LEN]),
    ]
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..300)
}

fn frame() -> impl Strategy<Value = Frame> {
    prop_oneof![
        (any::<u16>(), any::<bool>()).prop_map(|(version, wants_invalidations)| Frame::Hello {
            version,
            wants_invalidations
        }),
        key().prop_map(|key| Frame::Get { key }),
        (key(), bytes(), any::<u64>()).prop_map(|(key, value, ttl_ms)| Frame::Set {
            key,
            value,
            ttl_ms
        }),
        key().prop_map(|key| Frame::Del { key }),
        Just(Frame::Ping),
        (
            prop::collection::vec(any::<u16>(), 0..5),
            any::<u32>(),
            any::<u32>(),
            any::<u64>()
        )
            .prop_map(
                |(versions, max_frame, max_value, run_id)| Frame::Welcome(Welcome {
                    versions,
                    max_frame,
                    max_value,
                    run_id
                })
            ),
        (any::<bool>(), any::<u64>(), any::<u64>(), bytes()).prop_map(
            |(found, version, ttl_ms, value)| {
                let status = if found { Status::Ok } else { Status::NotFound };
                Frame::Reply(Reply {
                    status,
                    version,
                    ttl_ms,
                    value,
                })
            }
        ),
        (any::<u16>(), ".{0,40}").prop_map(|(code, message)| Frame::Error {
            code: ErrorCode(code),
            message
        }),
        prop::collection::vec((key(), any::<u64>()), 0..20)
            .prop_map(|entries| Frame::Invalidate { entries }),
        Just(Frame::Reset),
    ]
}

fn encoded(request_id: u32, frame: &Frame) -> Vec<u8> {
    let mut out = Vec::new();
    encode(request_id, frame, &mut out).unwrap();
    out
}

/// Decoding must not panic, and a decoded frame must re-encode to the same bytes.
fn check_canonical(input: &[u8]) {
    if let Ok(Some(Decoded {
        request_id,
        frame,
        len,
    })) = decode(input, DEFAULT_MAX_FRAME)
    {
        assert_eq!(
            encoded(request_id, &frame),
            &input[..len],
            "{frame:?} is not canonical"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn frames_round_trip(request_id in any::<u32>(), frame in frame()) {
        let bytes = encoded(request_id, &frame);
        let decoded = decode(&bytes, DEFAULT_MAX_FRAME).unwrap().unwrap();
        prop_assert_eq!(decoded, Decoded { request_id, frame, len: bytes.len() });
    }

    #[test]
    fn pipelined_frames_decode_in_order(frames in prop::collection::vec((any::<u32>(), frame()), 1..20)) {
        let mut stream = Vec::new();
        for (id, frame) in &frames {
            encode(*id, frame, &mut stream).unwrap();
        }
        let mut rest = &stream[..];
        for (id, frame) in frames {
            let decoded = decode(rest, DEFAULT_MAX_FRAME).unwrap().unwrap();
            prop_assert_eq!(decoded.request_id, id);
            prop_assert_eq!(decoded.frame, frame);
            rest = &rest[decoded.len..];
        }
        prop_assert!(rest.is_empty());
    }

    #[test]
    fn truncated_frames_wait_for_more(frame in frame(), cut in any::<prop::sample::Index>()) {
        let bytes = encoded(1, &frame);
        let end = cut.index(bytes.len());
        prop_assert_eq!(decode(&bytes[..end], DEFAULT_MAX_FRAME), Ok(None));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(50_000))]

    #[test]
    fn fuzz_random_bytes(input in prop::collection::vec(any::<u8>(), 0..64), opcode in prop::sample::select(vec![1u8, 2, 3, 4, 5, 0x80, 0x81, 0x82, 0x83, 0x84, 0x7F])) {
        // Random bodies behind a consistent length field and a real opcode reach the payload parsers.
        let mut framed = u32::try_from(input.len() + 6).unwrap().to_le_bytes().to_vec();
        framed.push(opcode);
        framed.extend_from_slice(&input);
        check_canonical(&framed);
        check_canonical(&input);
    }

    #[test]
    fn fuzz_mutated_frames(
        frame in frame(),
        flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..4),
    ) {
        let mut bytes = encoded(9, &frame);
        for (at, value) in flips {
            let i = at.index(bytes.len());
            bytes[i] = value;
        }
        check_canonical(&bytes);
    }
}
