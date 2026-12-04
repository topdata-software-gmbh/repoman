//! Framed request/response sections for the remote transport (research R5).
//!
//! A response is a sequence of `@@<section> <byte-length>\n` headers followed by
//! exactly that many payload bytes. Binary payloads are length-prefixed, never
//! base64-encoded. A login banner or stray stdout before the first `@@meta` is
//! tolerated within a bounded prefix; a short or oversized stream is a transport
//! failure, never a valid empty result (contracts/machine-repositories E11).

const HEADER_PREFIX: &[u8] = b"@@";
const META_BANNER_LIMIT: usize = 64 * 1024;
const MAX_SECTION_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameSection {
    pub name: String,
    pub payload: Vec<u8>,
}

impl FrameSection {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.payload).to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// The stream ended before a complete section arrived.
    Truncated,
    /// No `@@meta` header within the tolerated prefix.
    MissingMeta,
    /// A header was malformed or a section claimed an unreasonable size.
    Malformed,
    /// `meta` was not first or `done` was not last.
    BadOrder,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated frame"),
            Self::MissingMeta => write!(f, "missing meta section"),
            Self::Malformed => write!(f, "malformed frame header"),
            Self::BadOrder => write!(f, "unexpected frame order"),
        }
    }
}

/// Finds the byte offset of the first `@@meta` header within the banner prefix.
fn find_meta_start(bytes: &[u8]) -> Option<usize> {
    let limit = bytes.len().min(META_BANNER_LIMIT + 7);
    let haystack = &bytes[..limit];
    haystack.windows(7).position(|window| window == b"@@meta ")
}

/// Parses every framed section from a complete response buffer.
pub fn parse_frames(bytes: &[u8]) -> Result<Vec<FrameSection>, FrameError> {
    let start = find_meta_start(bytes).ok_or(FrameError::MissingMeta)?;
    let mut cursor = start;
    let mut sections = Vec::new();

    while cursor < bytes.len() {
        if !bytes[cursor..].starts_with(HEADER_PREFIX) {
            return Err(FrameError::Malformed);
        }
        let newline = bytes[cursor..]
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or(FrameError::Truncated)?;
        let header = std::str::from_utf8(&bytes[cursor + 2..cursor + newline])
            .map_err(|_| FrameError::Malformed)?;
        let (name, length) = header.rsplit_once(' ').ok_or(FrameError::Malformed)?;
        if name.is_empty() {
            return Err(FrameError::Malformed);
        }
        let length: usize = length.parse().map_err(|_| FrameError::Malformed)?;
        if length > MAX_SECTION_BYTES {
            return Err(FrameError::Malformed);
        }

        let payload_start = cursor + newline + 1;
        let payload_end = payload_start
            .checked_add(length)
            .ok_or(FrameError::Malformed)?;
        if payload_end > bytes.len() {
            return Err(FrameError::Truncated);
        }
        sections.push(FrameSection {
            name: name.to_string(),
            payload: bytes[payload_start..payload_end].to_vec(),
        });
        cursor = payload_end;

        if sections
            .first()
            .is_some_and(|section| section.name != "meta")
        {
            return Err(FrameError::BadOrder);
        }
        if sections
            .last()
            .is_some_and(|section| section.name == "done")
        {
            if cursor != bytes.len() {
                return Err(FrameError::BadOrder);
            }
            break;
        }
    }

    match sections.first() {
        Some(section) if section.name == "meta" => {}
        _ => return Err(FrameError::MissingMeta),
    }
    if !sections
        .last()
        .is_some_and(|section| section.name == "done")
    {
        return Err(FrameError::BadOrder);
    }
    Ok(sections)
}

/// Builds a frame, used by tests and by the local-sh parity transport.
#[cfg(test)]
pub fn encode_frames(sections: &[(&str, &[u8])]) -> Vec<u8> {
    let mut output = Vec::new();
    for (name, payload) in sections {
        output.extend_from_slice(format!("@@{name} {}\n", payload.len()).as_bytes());
        output.extend_from_slice(payload);
    }
    output
}

/// Metadata the script writes first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameMeta {
    pub exit: i32,
    pub git_version: String,
    pub truncated: bool,
}

impl FrameMeta {
    pub fn parse(text: &str) -> Self {
        let mut meta = Self::default();
        for pair in text.split_whitespace() {
            if let Some((key, value)) = pair.split_once('=') {
                match key {
                    "exit" => meta.exit = value.parse().unwrap_or(1),
                    "git" => meta.git_version = value.to_string(),
                    "truncated" => meta.truncated = value == "1" || value == "true",
                    _ => {}
                }
            }
        }
        meta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exact_length_prefixed_sections() {
        let frame = encode_frames(&[
            ("meta", b"exit=0 git=2.43.0 truncated=0"),
            ("status", b" M a\n"),
            ("done", b""),
        ]);
        let sections = parse_frames(&frame).unwrap();
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].name, "meta");
        assert_eq!(FrameMeta::parse(&sections[0].text()).git_version, "2.43.0");
        assert_eq!(sections[1].text(), " M a\n");
        assert_eq!(sections[2].name, "done");
    }

    #[test]
    fn preserves_binary_payloads() {
        let payload = [0u8, 159, 146, 150, 255, 10, 13];
        let frame = encode_frames(&[
            ("meta", b"exit=0 git=- truncated=0"),
            ("blob-old", &payload),
            ("done", b""),
        ]);
        let sections = parse_frames(&frame).unwrap();
        assert_eq!(sections[1].payload, payload);
    }

    #[test]
    fn skips_a_login_banner_before_meta() {
        let mut frame = b"Welcome to build-box\nLast login: today\n".to_vec();
        frame.extend_from_slice(&encode_frames(&[
            ("meta", b"exit=0 git=- truncated=0"),
            ("done", b""),
        ]));
        let sections = parse_frames(&frame).unwrap();
        assert_eq!(sections[0].name, "meta");
    }

    #[test]
    fn missing_meta_is_a_transport_failure() {
        assert_eq!(
            parse_frames(b"@@status 3\nabc@@done 0\n"),
            Err(FrameError::MissingMeta)
        );
    }

    #[test]
    fn truncated_section_is_an_error() {
        let frame = b"@@meta 6\nexit=0@@done 10\nab";
        assert_eq!(parse_frames(frame), Err(FrameError::Truncated));
    }

    #[test]
    fn oversized_section_is_rejected() {
        let frame = b"@@meta 999999999999\nexit=0";
        assert_eq!(parse_frames(frame), Err(FrameError::Malformed));
    }

    #[test]
    fn done_must_be_last() {
        let frame = encode_frames(&[("meta", b"exit=0"), ("done", b""), ("status", b"x")]);
        assert_eq!(parse_frames(&frame), Err(FrameError::BadOrder));
    }
}
