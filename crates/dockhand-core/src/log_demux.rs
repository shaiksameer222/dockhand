use bytes::{Buf, BytesMut};
use serde::{Deserialize, Serialize};

/// Docker Engine multiplexed log frame stream type (8-byte header).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogStream {
    Stdin,
    Stdout,
    Stderr,
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogFrame {
    pub stream: LogStream,
    pub text: String,
}

/// Hard cap to prevent pathological/corrupted frame headers from allocating unbounded RAM.
pub const MAX_LOG_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Stateful demultiplexer for Docker Engine's multiplexed stdout/stderr stream.
///
/// Header format: `[stream_type: u8, 0, 0, 0, payload_len_be: u32]`.
/// Safely handles arbitrary chunk splits, zero-length frames, invalid UTF-8 sequences,
/// and non-multiplexed TTY raw byte streams.
pub struct LogDemuxer {
    buf: BytesMut,
    max_frame_bytes: usize,
    raw_fallback: bool,
}

impl Default for LogDemuxer {
    fn default() -> Self {
        Self::new(false)
    }
}

impl LogDemuxer {
    pub fn new(raw_tty: bool) -> Self {
        Self {
            buf: BytesMut::new(),
            max_frame_bytes: MAX_LOG_FRAME_BYTES,
            raw_fallback: raw_tty,
        }
    }

    pub fn with_max_frame_bytes(mut self, max_frame_bytes: usize) -> Self {
        self.max_frame_bytes = max_frame_bytes.max(1);
        self
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<LogFrame> {
        if chunk.is_empty() {
            return Vec::new();
        }
        if self.raw_fallback {
            return vec![LogFrame {
                stream: LogStream::Raw,
                text: String::from_utf8_lossy(chunk).into_owned(),
            }];
        }

        self.buf.extend_from_slice(chunk);
        let mut frames = Vec::new();

        loop {
            if self.buf.len() < 8 {
                break;
            }

            let stream_byte = self.buf[0];
            let reserved_ok = self.buf[1] == 0 && self.buf[2] == 0 && self.buf[3] == 0;
            let len = u32::from_be_bytes([self.buf[4], self.buf[5], self.buf[6], self.buf[7]])
                as usize;

            let stream = match (stream_byte, reserved_ok) {
                (0, true) => LogStream::Stdin,
                (1, true) => LogStream::Stdout,
                (2, true) => LogStream::Stderr,
                _ => {
                    // Not a valid Docker multiplexed header — flush as raw text to avoid hanging.
                    let raw = self.buf.split();
                    frames.push(LogFrame {
                        stream: LogStream::Raw,
                        text: String::from_utf8_lossy(&raw).into_owned(),
                    });
                    break;
                }
            };

            if len > self.max_frame_bytes {
                // Corrupted or hostile frame length — drop header and emit raw remainder.
                let raw = self.buf.split();
                frames.push(LogFrame {
                    stream: LogStream::Raw,
                    text: String::from_utf8_lossy(&raw).into_owned(),
                });
                break;
            }

            if self.buf.len() < 8 + len {
                break;
            }

            self.buf.advance(8);
            let payload = self.buf.split_to(len);
            if len > 0 {
                frames.push(LogFrame {
                    stream,
                    text: String::from_utf8_lossy(&payload).into_owned(),
                });
            }
        }

        frames
    }

    pub fn flush(&mut self) -> Option<LogFrame> {
        if self.buf.is_empty() {
            return None;
        }
        let rest = self.buf.split();
        Some(LogFrame {
            stream: LogStream::Raw,
            text: String::from_utf8_lossy(&rest).into_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn encode_frame(stream: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.push(stream);
        out.extend_from_slice(&[0, 0, 0]);
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn demux_handles_split_headers_and_zero_length() {
        let mut demux = LogDemuxer::default();
        let mut data = encode_frame(1, b"hello ");
        data.extend_from_slice(&encode_frame(1, b""));
        data.extend_from_slice(&encode_frame(2, b"warn!\n"));

        let mut got = Vec::new();
        for byte in &data {
            got.extend(demux.push(&[*byte]));
        }
        assert_eq!(
            got,
            vec![
                LogFrame {
                    stream: LogStream::Stdout,
                    text: "hello ".into()
                },
                LogFrame {
                    stream: LogStream::Stderr,
                    text: "warn!\n".into()
                },
            ]
        );
    }

    #[test]
    fn demux_handles_corrupted_large_length() {
        let mut demux = LogDemuxer::default().with_max_frame_bytes(64);
        let mut bad = vec![1, 0, 0, 0];
        bad.extend_from_slice(&u32::MAX.to_be_bytes());
        bad.extend_from_slice(b"tail");
        let got = demux.push(&bad);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].stream, LogStream::Raw);
    }

    proptest! {
        #[test]
        fn demux_never_panics_on_arbitrary_bytes(chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..24)) {
            let mut demux = LogDemuxer::default().with_max_frame_bytes(256);
            for c in chunks {
                let _ = demux.push(&c);
            }
            let _ = demux.flush();
        }

        #[test]
        fn demux_roundtrips_valid_utf8_frames(
            entries in prop::collection::vec((1u8..=2u8, "[a-zA-Z0-9 _\\-\n]{1,32}"), 1..10),
            split_size in 1usize..17usize
        ) {
            let mut wire = Vec::new();
            for (s, msg) in &entries {
                wire.extend_from_slice(&encode_frame(*s, msg.as_bytes()));
            }
            let mut demux = LogDemuxer::default();
            let mut got = Vec::new();
            for chunk in wire.chunks(split_size) {
                got.extend(demux.push(chunk));
            }
            prop_assert_eq!(got.len(), entries.len());
            for ((s, msg), frame) in entries.iter().zip(got.iter()) {
                let expected_stream = if *s == 1 { LogStream::Stdout } else { LogStream::Stderr };
                prop_assert_eq!(frame.stream, expected_stream);
                prop_assert_eq!(&frame.text, msg);
            }
        }
    }
}
