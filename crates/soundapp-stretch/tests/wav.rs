use std::path::Path;

use soundapp_stretch::wav::{
    decode_wav, encode_wav_f32_stereo, read_wav_file, write_wav_f32_stereo,
};

fn build_wav(tag: u16, bits: u16, channels: u16, rate: u32, data: &[u8]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = rate * block_align as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + 8 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn build_extensible_wav(
    subformat: u16,
    bits: u16,
    channels: u16,
    rate: u32,
    data: &[u8],
) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = rate * block_align as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + 8 + 16 + 24 + 8 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&0xFFFEu16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(&22u16.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&subformat.to_le_bytes());
    out.extend_from_slice(&[
        0, 0, 0, 0, 0x10, 0, 0x80, 0, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ]);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

#[test]
fn decode_pcm16_stereo() {
    let mut data = Vec::new();
    for v in [i16::MIN, i16::MAX, 0, 16384] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    let w = decode_wav(&build_wav(1, 16, 2, 48000, &data)).unwrap();
    assert_eq!(w.sample_rate, 48000);
    assert_eq!(w.frames, 2);
    let expected = [
        i16::MIN as f32 / 32768.0,
        i16::MAX as f32 / 32768.0,
        0.0,
        16384.0 / 32768.0,
    ];
    for (a, b) in w.samples.iter().zip(&expected) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn decode_pcm24_stereo() {
    let mut data = Vec::new();
    for v in [0x800000i32, 0x7FFFFF, 0, -1] {
        let b = v.to_le_bytes();
        data.extend_from_slice(&b[0..3]);
    }
    let w = decode_wav(&build_wav(1, 24, 2, 44100, &data)).unwrap();
    assert_eq!(w.frames, 2);
    let expected = [-1.0f32, 8388607.0 / 8388608.0, 0.0, -1.0 / 8388608.0];
    for (a, b) in w.samples.iter().zip(&expected) {
        assert_eq!(a, b);
    }
}

#[test]
fn decode_pcm32_stereo() {
    let mut data = Vec::new();
    for v in [i32::MIN, i32::MAX, 0, -2147483647] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    let w = decode_wav(&build_wav(1, 32, 2, 96000, &data)).unwrap();
    let expected = [
        i32::MIN as f32 / 2147483648.0,
        i32::MAX as f32 / 2147483648.0,
        0.0,
        -2147483647.0 / 2147483648.0,
    ];
    for (a, b) in w.samples.iter().zip(&expected) {
        assert_eq!(a, b);
    }
}

#[test]
fn decode_float32_stereo_is_bit_exact() {
    let vals: [f32; 4] = [0.1234567, -0.75, -0.0, 1.0];
    let mut data = Vec::new();
    for v in vals {
        data.extend_from_slice(&v.to_le_bytes());
    }
    let w = decode_wav(&build_wav(3, 32, 2, 48000, &data)).unwrap();
    for (a, b) in w.samples.iter().zip(&vals) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn decode_mono_is_duplicated() {
    let mut data = Vec::new();
    for v in [i16::MIN, 16384, i16::MAX] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    let w = decode_wav(&build_wav(1, 16, 1, 22050, &data)).unwrap();
    assert_eq!(w.frames, 3);
    let expected = [-1.0f32, 0.5, 32767.0 / 32768.0];
    for (i, e) in expected.iter().enumerate() {
        assert_eq!(w.samples[2 * i], *e);
        assert_eq!(w.samples[2 * i + 1], *e);
    }
}

#[test]
fn decode_skips_unknown_and_odd_padded_chunks() {
    // JUNK chunk with odd size (5) must be skipped including its pad byte.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&1000u32.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"JUNK");
    bytes.extend_from_slice(&5u32.to_le_bytes());
    bytes.extend_from_slice(&[1, 2, 3, 4, 5, 0]);
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&48000u32.to_le_bytes());
    bytes.extend_from_slice(&(48000u32 * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"LIST");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(b"hi");
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&16384i16.to_le_bytes());
    bytes.extend_from_slice(&(-16384i16).to_le_bytes());
    let w = decode_wav(&bytes).unwrap();
    assert_eq!(w.frames, 1);
    assert_eq!(w.samples, vec![0.5, -0.5]);
}

#[test]
fn decode_extensible_pcm16() {
    let data: Vec<u8> = [i16::MIN, 0, i16::MAX, 0]
        .iter()
        .flat_map(|v: &i16| v.to_le_bytes())
        .collect();
    let w = decode_wav(&build_extensible_wav(1, 16, 2, 48000, &data)).unwrap();
    assert_eq!(w.frames, 2);
    assert_eq!(w.samples, vec![-1.0, 0.0, 32767.0 / 32768.0, 0.0]);
}

#[test]
fn decode_errors_are_loud() {
    assert!(decode_wav(b"").is_err());
    assert!(decode_wav(b"RIFF\x00\x00\x00\x00WAVE").is_err()); // missing fmt/data
    let data = [0u8; 4];
    assert!(decode_wav(&build_wav(1, 8, 2, 48000, &data)).is_err()); // 8-bit unsupported
    assert!(decode_wav(&build_wav(2, 16, 2, 48000, &data)).is_err()); // ADPCM unsupported
    assert!(decode_wav(&build_wav(1, 16, 3, 48000, &[0u8; 6])).is_err()); // 3 channels
    assert!(decode_wav(&build_wav(1, 16, 2, 48000, &[0u8; 3])).is_err()); // partial frame
                                                                          // Data chunk size beyond the end of file.
    let mut truncated = build_wav(1, 16, 2, 48000, &[0u8; 4]);
    let n = truncated.len();
    truncated[n - 8..n - 4].copy_from_slice(&999u32.to_le_bytes());
    assert!(decode_wav(&truncated).is_err());
}

#[test]
fn encode_decode_f32_stereo_round_trip() {
    let samples: Vec<f32> = (0..200)
        .map(|i| ((i as f32) * 0.11).sin() * if i % 2 == 0 { 0.9 } else { 0.3 })
        .collect();
    let bytes = encode_wav_f32_stereo(48000, &samples).unwrap();
    assert_eq!(bytes.len(), 44 + samples.len() * 4);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let w = decode_wav(&bytes).unwrap();
    assert_eq!(w.sample_rate, 48000);
    assert_eq!(w.frames, samples.len() / 2);
    for (a, b) in w.samples.iter().zip(&samples) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn file_round_trip() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("soundapp_stretch_wav_roundtrip.wav");
    let samples: Vec<f32> = (0..64).map(|i| (i as f32 - 32.0) / 64.0).collect();
    write_wav_f32_stereo(&path, 44100, &samples).unwrap();
    let w = read_wav_file(&path).unwrap();
    assert_eq!(w.sample_rate, 44100);
    assert_eq!(w.frames, 32);
    for (a, b) in w.samples.iter().zip(&samples) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    let _ = std::fs::remove_file(&path);
}
