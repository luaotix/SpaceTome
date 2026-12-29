//! Contracts shared by the synchronous tools and the asynchronous pipe adapter.
#![forbid(unsafe_code)]
pub mod window;

use sha2::{Digest, Sha256};
use space_core::stats::LIMIT;
use std::path::Path;

pub fn id(path: &Path) -> String {
    let spelling = path.to_string_lossy().replace('/', "\\");
    let key = spelling
        .trim_start_matches(r"\\?\")
        .trim_end_matches('\\')
        .to_uppercase();
    format!("{:X}", Sha256::digest(key.as_bytes()))[..16].into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pipe {
    SpaceInput,
    SpaceClip,
    Flush,
    SpaceMonitor,
    HostNotice,
    MonitorClick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ReadoutClick {
    Network = 1,
    Settings = 2,
}

impl Pipe {
    pub fn name(self, profile: &Path) -> String {
        let kind = match self {
            Self::SpaceInput => "SpaceInput",
            Self::SpaceClip => "SpaceClip",
            Self::Flush => "SpaceTome.Flush",
            Self::SpaceMonitor => "SpaceMonitor",
            Self::HostNotice => "SpaceTome.Notice",
            Self::MonitorClick => "SpaceMonitor.Click",
        };
        format!(r"\\.\pipe\{kind}.v1.{}", id(profile))
    }
}

/// Request precondition and response identity on the verified loopback API.
pub const WEB_GENERATION_HEADER: &str = "x-spacedata-generation";

pub const FLUSH_REQUEST: u8 = 1;
pub const CLIP_BYTES: usize = 144 * 1024 * 1024;
/// A SpaceInput-only control frame outside the valid V1 length range.
/// It carries no batch and its acknowledgement never settles a pending file.
pub const RECORDING_PROBE: [u8; 4] = *b"RDY1";

/// V1 frames use an unsigned little-endian byte count. Reject bad lengths
/// before any allocation or write, on both sides of the connection.
pub fn encode_length(n: usize) -> Option<[u8; 4]> {
    (1..=LIMIT).contains(&n).then(|| (n as u32).to_le_bytes())
}

pub fn decode_length(header: [u8; 4]) -> Option<usize> {
    let n = u32::from_le_bytes(header) as usize;
    (1..=LIMIT).contains(&n).then_some(n)
}

/// Input confirms one committed batch. Flush confirms the whole pending queue.
/// A missing reply is a transport error, never permission to remove a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Ack {
    Unconfirmed = 0,
    Confirmed = 1,
}

impl Ack {
    pub fn from_byte(byte: u8) -> Self {
        if byte == Self::Confirmed as u8 {
            Self::Confirmed
        } else {
            Self::Unconfirmed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v1_wire_contract() {
        let profile = Path::new(r"C:\Test\Profile");
        assert_eq!(
            Pipe::SpaceInput.name(profile),
            r"\\.\pipe\SpaceInput.v1.F3682DEEA0286407"
        );
        assert_eq!(
            Pipe::Flush.name(Path::new("c:/test/Profile/")),
            r"\\.\pipe\SpaceTome.Flush.v1.F3682DEEA0286407"
        );
        for n in [0, 4_194_305, u32::MAX] {
            assert_eq!(encode_length(n as usize), None);
            assert_eq!(decode_length(n.to_le_bytes()), None);
        }
        for (n, bytes) in [
            (1, [1, 0, 0, 0]),
            (0x030201, [1, 2, 3, 0]),
            (4_194_304, [0, 0, 64, 0]),
        ] {
            assert_eq!(encode_length(n), Some(bytes));
            assert_eq!(decode_length(bytes), Some(n));
        }
        assert_eq!(FLUSH_REQUEST, 1);
        assert_eq!(RECORDING_PROBE, *b"RDY1");
        assert_eq!(decode_length(RECORDING_PROBE), None);
        for n in 0..=255 {
            assert_eq!(Ack::from_byte(n) == Ack::Confirmed, n == 1);
        }
    }
}
