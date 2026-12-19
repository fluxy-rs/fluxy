use fluxy_proto::{MAX_CONTROL_FRAME, ProtoError, decode_frame};

/// Deterministic malformed-input test; cargo-fuzz can reuse decode_frame.
///
/// Every input here must be rejected. A panic is a bug, and so is a silent
/// `Ok`: the protocol notes claim an oversized frame is refused before its
/// body is decoded and that a malformed one never gets through, and neither
/// claim was asserted before - the test discarded every result.
#[test]
fn malformed_frames_are_rejected() {
    for len in 0..512usize {
        for fill in [0u8, 1, 0x7f, 0x80, 0xff, 0x41] {
            let bytes = vec![fill; len];
            assert!(
                decode_frame(&bytes).is_err(),
                "{len} bytes filled with {fill:#04x} decoded as a frame"
            );
        }
    }

    for declared in [0u32, 1, 4, 8, u32::MAX] {
        let mut frame = declared.to_be_bytes().to_vec();
        frame.extend(std::iter::repeat_n(0x41, 32));
        assert!(
            decode_frame(&frame).is_err(),
            "a declared length of {declared} with a 32-byte body decoded"
        );
    }
}

/// The length prefix decides which refusal comes back, and the body is only
/// decoded once the prefix and the buffer agree.
#[test]
fn the_length_prefix_selects_the_error() {
    assert!(matches!(decode_frame(&[]), Err(ProtoError::FrameTooShort)));
    assert!(matches!(
        decode_frame(&[0, 0, 0, 8]),
        Err(ProtoError::LengthMismatch {
            declared: 8,
            actual: 0
        })
    ));

    let mut huge = u32::MAX.to_be_bytes().to_vec();
    huge.extend_from_slice(&[0; 16]);
    assert!(matches!(
        decode_frame(&huge),
        Err(ProtoError::FrameTooLarge(_, MAX_CONTROL_FRAME))
    ));

    // The prefix and the buffer agree here, so the refusal has to come from
    // the envelope decoder rather than from the length check.
    let mut garbage = 4u32.to_be_bytes().to_vec();
    garbage.extend_from_slice(&[0xff; 4]);
    assert!(matches!(decode_frame(&garbage), Err(ProtoError::Decode(_))));
}
