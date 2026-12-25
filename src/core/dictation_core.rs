use std::fmt;

use serde::Deserialize;

pub const SAMPLE_RATE: u32 = 16_000;
pub const REC_SECONDS: usize = 20;
pub const MAX_REC_BYTES: usize = SAMPLE_RATE as usize * 2 * REC_SECONDS;
pub const MIN_AUDIO_BYTES: usize = SAMPLE_RATE as usize;

#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn parse(raw: &str) -> Option<Self> {
        let first_line = raw.lines().next().unwrap_or("");
        let trimmed = first_line.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(Self(trimmed.to_string()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([REDACTED])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationState {
    Idle,
    Recording,
    Transcribing,
    NoKey,
    Failed,
}

impl DictationState {
    pub fn start(self, has_key: bool) -> Self {
        if self == Self::Recording {
            return self;
        }
        if !has_key {
            return Self::NoKey;
        }
        Self::Recording
    }

    pub fn stop(self, recorded_bytes: usize) -> Self {
        if self != Self::Recording {
            return self;
        }
        if recorded_bytes < MIN_AUDIO_BYTES {
            Self::Idle
        } else {
            Self::Transcribing
        }
    }

    pub fn finish(self, ok: bool) -> Self {
        if self != Self::Transcribing {
            return self;
        }
        if ok {
            Self::Idle
        } else {
            Self::Failed
        }
    }
}

pub fn build_wav_16khz_mono(pcm: &[u8]) -> Vec<u8> {
    let data_len = pcm.len().min(u32::MAX as usize - 36) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&pcm[..data_len as usize]);
    out
}

#[derive(Deserialize)]
struct DeepgramResponse {
    results: Option<DeepgramResults>,
}

#[derive(Deserialize)]
struct DeepgramResults {
    channels: Option<Vec<DeepgramChannel>>,
}

#[derive(Deserialize)]
struct DeepgramChannel {
    alternatives: Option<Vec<DeepgramAlternative>>,
}

#[derive(Deserialize)]
struct DeepgramAlternative {
    transcript: Option<String>,
}

pub fn extract_transcript(json_bytes: &[u8]) -> Option<String> {
    let parsed: DeepgramResponse = serde_json::from_slice(json_bytes).ok()?;
    let transcript = parsed
        .results?
        .channels?
        .into_iter()
        .next()?
        .alternatives?
        .into_iter()
        .next()?
        .transcript?;
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_wav_header() {
        let pcm = vec![0u8; 64];
        let wav = build_wav_16khz_mono(&pcm);
        assert_eq!(wav.len(), 108);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 64);
    }

    #[test]
    fn extracts_unicode_transcript_from_deepgram_json() {
        let resp = br#"{"results":{"channels":[{"alternatives":[{"transcript":"  Buy caf\u00e9 milk  "}]}]}}"#;
        assert_eq!(extract_transcript(resp).as_deref(), Some("Buy café milk"));
        assert_eq!(
            extract_transcript(
                br#"{"results":{"channels":[{"alternatives":[{"transcript":"   "}]}]}}"#
            ),
            None
        );
    }

    #[test]
    fn redacts_api_key_in_debug() {
        let key = ApiKey::parse("dg_secret_value\nsecond_line").unwrap();
        assert_eq!(key.as_str(), "dg_secret_value");
        assert!(!format!("{key:?}").contains("dg_secret_value"));
    }
}
