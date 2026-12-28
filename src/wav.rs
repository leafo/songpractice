// Reads recordings that are already in the player's own format, 44.1 kHz 16-bit stereo
// WAV, without FFmpeg.
use anyhow::{Context, Result};
use std::path::Path;

// Returns None for any other format.
pub fn read(path: &Path) -> Result<Option<Vec<f32>>> {
    if path.extension().is_none_or(|x| x != "wav") {
        return Ok(None);
    }
    let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
    Ok(samples(&bytes))
}

fn samples(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut rest = &bytes[12..];
    let mut supported = false;
    loop {
        let (header, body) = rest.split_at_checked(8)?;
        let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        let chunk = &body[..size.min(body.len())];
        match &header[..4] {
            b"fmt " => {
                let field = |i| Some(u16::from_le_bytes([*chunk.get(i)?, *chunk.get(i + 1)?]));
                let rate = u32::from_le_bytes(chunk.get(4..8)?.try_into().unwrap());
                // PCM, stereo, 16 bits.
                supported = field(0)? == 1
                    && field(2)? == 2
                    && rate == crate::audio::RATE as u32
                    && field(14)? == 16;
            }
            b"data" => {
                return supported.then(|| {
                    let samples = chunk.as_chunks::<2>().0.iter();
                    samples
                        .map(|&s| f32::from(i16::from_le_bytes(s)) / 32768.)
                        .collect()
                });
            }
            _ => {}
        }
        // Chunks are padded to an even length.
        rest = body.get(size + size % 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, extra: &[u8]) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
        v.extend(channels.to_le_bytes());
        v.extend(44100u32.to_le_bytes());
        v.extend(176_400u32.to_le_bytes());
        v.extend([4, 0, 16, 0]);
        v.extend(extra);
        v.extend(b"data\x04\0\0\0\0\x40\0\x80");
        v
    }

    #[test]
    fn reads_stereo_pcm_and_leaves_other_formats_to_ffmpeg() {
        assert_eq!(samples(&wav(2, b"")), Some(vec![0.5, -1.]));
        // An odd chunk before the samples.
        assert_eq!(
            samples(&wav(2, b"LIST\x03\0\0\0abc\0")),
            Some(vec![0.5, -1.])
        );
        assert_eq!(samples(&wav(1, b"")), None);
        assert_eq!(samples(b"RIFF"), None);
    }
}
