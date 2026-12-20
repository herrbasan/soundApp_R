//! Minimal RIFF/WAVE reader/writer for the offline CLI: PCM 16/24/32-bit int and IEEE float32
//! input (mono or stereo, delivered as interleaved stereo f32) and IEEE float32 stereo output.

use std::fmt;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WavError(pub String);

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WavError {}

pub struct WavData {
    pub sample_rate: u32,
    pub frames: usize,
    /// Interleaved stereo `[L0, R0, L1, R1, ...]`, `len() == 2 * frames`.
    pub samples: Vec<f32>,
}

fn le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

struct Fmt {
    format: u16,
    channels: u16,
    sample_rate: u32,
    block_align: u16,
    bits: u16,
}

pub fn read_wav_file(path: &Path) -> Result<WavData, WavError> {
    let bytes =
        fs::read(path).map_err(|e| WavError(format!("cannot read {}: {e}", path.display())))?;
    decode_wav(&bytes)
}

pub fn decode_wav(bytes: &[u8]) -> Result<WavData, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError("not a RIFF/WAVE file".into()));
    }
    let mut fmt: Option<Fmt> = None;
    let mut off = 12usize;
    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let size = le_u32(bytes, off + 4) as usize;
        let start = off + 8;
        if size > bytes.len() - start {
            return Err(WavError(format!(
                "chunk {:?} size {size} exceeds the file length",
                String::from_utf8_lossy(id)
            )));
        }
        let data = &bytes[start..start + size];
        match id {
            b"fmt " => fmt = Some(parse_fmt(data)?),
            b"data" => {
                let f = fmt
                    .as_ref()
                    .ok_or_else(|| WavError("data chunk before fmt chunk".into()))?;
                let samples = decode_samples(f, data)?;
                return Ok(WavData {
                    sample_rate: f.sample_rate,
                    frames: samples.len() / 2,
                    samples,
                });
            }
            _ => {}
        }
        off = start + size + (size & 1);
    }
    Err(WavError("missing data chunk".into()))
}

fn parse_fmt(d: &[u8]) -> Result<Fmt, WavError> {
    if d.len() < 16 {
        return Err(WavError("fmt chunk shorter than 16 bytes".into()));
    }
    let mut format = le_u16(d, 0);
    let channels = le_u16(d, 2);
    let sample_rate = le_u32(d, 4);
    let block_align = le_u16(d, 12);
    let bits = le_u16(d, 14);
    if format == 0xFFFE {
        if d.len() < 40 {
            return Err(WavError(
                "WAVE_FORMAT_EXTENSIBLE fmt chunk shorter than 40 bytes".into(),
            ));
        }
        let guid = &d[24..40];
        const TAIL: [u8; 14] = [
            0, 0, 0, 0, 0x10, 0, 0x80, 0, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
        ];
        if guid[2..16] != TAIL {
            return Err(WavError(
                "unsupported WAVE_FORMAT_EXTENSIBLE subformat GUID".into(),
            ));
        }
        format = le_u16(guid, 0);
    }
    if channels != 1 && channels != 2 {
        return Err(WavError(format!(
            "unsupported channel count {channels}: only mono and stereo are accepted"
        )));
    }
    let bytes_per_sample: u32 = match (format, bits) {
        (1, 16) => 2,
        (1, 24) => 3,
        (1, 32) => 4,
        (3, 32) => 4,
        (1, b) => {
            return Err(WavError(format!(
                "unsupported PCM bit depth {b}: expected 16, 24 or 32"
            )))
        }
        (3, b) => {
            return Err(WavError(format!(
                "unsupported IEEE float bit depth {b}: expected 32"
            )))
        }
        (t, _) => {
            return Err(WavError(format!(
                "unsupported WAV format tag {t}: expected PCM (1) or IEEE float (3)"
            )))
        }
    };
    if block_align as u32 != channels as u32 * bytes_per_sample {
        return Err(WavError(format!(
            "block align {block_align} does not match {channels} channel(s) x {bytes_per_sample} bytes"
        )));
    }
    Ok(Fmt {
        format,
        channels,
        sample_rate,
        block_align,
        bits,
    })
}

fn decode_samples(f: &Fmt, data: &[u8]) -> Result<Vec<f32>, WavError> {
    let frame_bytes = f.block_align as usize;
    if data.len() % frame_bytes != 0 {
        return Err(WavError(format!(
            "data chunk length {} is not a whole number of {frame_bytes}-byte frames",
            data.len()
        )));
    }
    let bps = frame_bytes / f.channels as usize;
    let sample = |b: &[u8]| -> f32 {
        match (f.format, f.bits) {
            (1, 16) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
            (1, 24) => {
                let v = (b[0] as i32) | ((b[1] as i32) << 8) | ((b[2] as i32) << 16);
                ((v << 8) >> 8) as f32 / 8388608.0
            }
            (1, 32) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2147483648.0,
            (3, 32) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            _ => unreachable!("format/bits validated in parse_fmt"),
        }
    };
    let frames = data.len() / frame_bytes;
    let mut out = Vec::with_capacity(frames * 2);
    for frame in data.chunks_exact(frame_bytes) {
        let l = sample(&frame[..bps]);
        if f.channels == 1 {
            out.push(l);
            out.push(l);
        } else {
            out.push(l);
            out.push(sample(&frame[bps..bps * 2]));
        }
    }
    Ok(out)
}

pub fn encode_wav_f32_stereo(sample_rate: u32, samples: &[f32]) -> Result<Vec<u8>, WavError> {
    assert!(
        samples.len() % 2 == 0,
        "interleaved stereo sample count must be even"
    );
    let data_bytes = samples
        .len()
        .checked_mul(4)
        .ok_or_else(|| WavError("output exceeds addressable memory".into()))?
        as u64;
    let byte_rate = sample_rate as u64 * 8;
    let riff_size = 36 + data_bytes;
    if data_bytes > u32::MAX as u64 || riff_size > u32::MAX as u64 || byte_rate > u32::MAX as u64 {
        return Err(WavError("output exceeds the 4 GiB RIFF size limit".into()));
    }
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(riff_size as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(byte_rate as u32).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Ok(out)
}

pub fn write_wav_f32_stereo(
    path: &Path,
    sample_rate: u32,
    samples: &[f32],
) -> Result<(), WavError> {
    let bytes = encode_wav_f32_stereo(sample_rate, samples)?;
    fs::write(path, bytes).map_err(|e| WavError(format!("cannot write {}: {e}", path.display())))
}
