//! Stored sounds: 48 kHz, 16-bit, stereo WAV files. Plus the analysis done on them
//! (waveform peaks, loudness).
//!
//! Every sound is converted to this one format on import, so playback never decodes or
//! resamples and long sounds can stream straight from disk.

use crate::mixer::RATE;
use anyhow::{Context, Result};
use std::path::Path;

/// Writes interleaved stereo f32 at 48 kHz as a 16-bit WAV (atomically: tmp + rename).
pub fn write_wav(path: &Path, stereo: &[f32]) -> Result<()> {
    let spec = hound::WavSpec { channels: 2, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let tmp = path.with_extension("wav.tmp");
    {
        let mut w = hound::WavWriter::create(&tmp, spec).with_context(|| format!("create {}", tmp.display()))?;
        let mut i16w = w.get_i16_writer(stereo.len() as u32);
        for &s in stereo {
            i16w.write_sample(to_i16(s));
        }
        i16w.flush()?;
        w.finalize()?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("rename to {}", path.display()))?;
    Ok(())
}

#[inline]
pub fn to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Number of frames in a stored sound.
pub fn wav_frames(path: &Path) -> Result<usize> {
    let r = hound::WavReader::open(path).with_context(|| format!("open {}", path.display()))?;
    Ok(r.duration() as usize)
}

/// Reads frames `start..end` (clamped) of a stored sound as interleaved i16 stereo.
pub fn read_wav_range(path: &Path, start: usize, end: usize) -> Result<Vec<i16>> {
    let mut r = hound::WavReader::open(path).with_context(|| format!("open {}", path.display()))?;
    let spec = r.spec();
    anyhow::ensure!(
        spec.channels == 2 && spec.bits_per_sample == 16 && spec.sample_rate == RATE,
        "{} is not a Boarder sound file",
        path.display()
    );
    let total = r.duration() as usize;
    let end = end.min(total);
    let start = start.min(end);
    r.seek(start as u32)?;
    let n = (end - start) * 2;
    let mut out = Vec::with_capacity(n);
    for s in r.samples::<i16>().take(n) {
        out.push(s?);
    }
    Ok(out)
}

/// Reads a whole stored sound as f32 (for analysis and the trim editor).
pub fn read_wav_f32(path: &Path) -> Result<Vec<f32>> {
    Ok(read_wav_range(path, 0, usize::MAX)?.into_iter().map(|s| s as f32 / 32768.0).collect())
}

/// Converts interleaved audio with any channel count to stereo.
pub fn to_stereo(input: &[f32], channels: usize) -> Vec<f32> {
    match channels {
        0 => vec![],
        1 => input.iter().flat_map(|&s| [s, s]).collect(),
        2 => input.to_vec(),
        n => input
            .chunks_exact(n)
            .flat_map(|f| {
                // L/R plus the centre channel (5.1 / 7.1 order: L R C ...), at -3 dB.
                let c = f[2] * std::f32::consts::FRAC_1_SQRT_2;
                [f[0] + c, f[1] + c]
            })
            .collect(),
    }
}

/// Waveform overview: `buckets` peak values (0-255) of the mono mix.
pub fn peaks(stereo: &[f32], buckets: usize) -> Vec<u8> {
    let frames = stereo.len() / 2;
    if frames == 0 || buckets == 0 {
        return vec![0; buckets];
    }
    (0..buckets)
        .map(|b| {
            let a = b * frames / buckets;
            let z = ((b + 1) * frames / buckets).max(a + 1).min(frames);
            let p = stereo[a * 2..z * 2]
                .chunks_exact(2)
                .map(|f| ((f[0] + f[1]) * 0.5).abs())
                .fold(0f32, f32::max);
            (p.min(1.0) * 255.0).round() as u8
        })
        .collect()
}

/// Gain (dB) that brings a sound to a common loudness, so sounds from different sources land
/// at a similar volume. Measures short-term RMS over 100 ms windows, averages the loudest
/// tenth (what you actually hear), and caps the gain so peaks stay below -0.2 dBFS.
pub fn normalize_gain_db(stereo: &[f32]) -> f32 {
    const TARGET_DB: f32 = -14.0;
    let win = (RATE / 10) as usize;
    let mut rms: Vec<f32> = stereo
        .chunks(win * 2)
        .map(|w| {
            let n = (w.len() / 2).max(1) as f32;
            (w.chunks_exact(2).map(|f| ((f[0] + f[1]) * 0.5).powi(2)).sum::<f32>() / n).sqrt()
        })
        .filter(|&r| r > 0.001) // ignore silence (-60 dB)
        .collect();
    if rms.is_empty() {
        return 0.0;
    }
    rms.sort_by(|a, b| b.total_cmp(a));
    let top = &rms[..(rms.len() / 10).max(1)];
    let loud = top.iter().sum::<f32>() / top.len() as f32;
    let loud_db = 20.0 * loud.log10();
    let peak = stereo.iter().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
    let max_gain = -0.2 - 20.0 * peak.log10();
    (TARGET_DB - loud_db).min(max_gain).clamp(-24.0, 18.0)
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_roundtrip_and_range() {
        let dir = std::env::temp_dir().join(format!("boarder-pcm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.wav");
        let x: Vec<f32> = (0..2000).map(|i| ((i % 200) as f32 / 200.0) - 0.5).collect();
        write_wav(&p, &x).unwrap();
        assert_eq!(wav_frames(&p).unwrap(), 1000);
        let r = read_wav_range(&p, 100, 110).unwrap();
        assert_eq!(r.len(), 20);
        assert_eq!(r[0], to_i16(x[200]));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn quiet_sounds_get_boosted_loud_ones_cut() {
        let quiet: Vec<f32> = (0..96_000).map(|i| if (i / 2) % 2 == 0 { 0.02 } else { -0.02 }).collect();
        let loud: Vec<f32> = (0..96_000).map(|i| ((i / 2) as f32 * 0.05).sin() * 0.9).collect();
        assert!(normalize_gain_db(&quiet) > 6.0);
        assert!(normalize_gain_db(&loud) < 0.5);
        assert_eq!(normalize_gain_db(&vec![0.0; 1000]), 0.0);
    }
}
