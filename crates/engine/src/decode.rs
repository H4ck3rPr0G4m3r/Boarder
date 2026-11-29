//! Decoding imported files (MP3, WAV, OGG, FLAC, MP4/M4A) into 48 kHz stereo f32.

use crate::mixer::RATE;
use crate::{pcm, resample};
use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;

/// Imports longer than this are refused (a soundboard is not a music player).
pub const MAX_SECONDS: f64 = 15.0 * 60.0;

#[derive(Clone, Debug, Serialize)]
pub struct TrackInfo {
    pub id: u32,
    /// "Mix", "Discord", ... for BettrFTHR clips; "Track 2" otherwise.
    pub name: String,
    pub channels: usize,
    pub rate: u32,
    pub duration: f64,
}

fn open(source: Box<dyn MediaSource>, ext: Option<&str>) -> Result<Box<dyn FormatReader>> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(e) = ext {
        hint.with_extension(e);
    }
    symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| anyhow!("unsupported or damaged file ({e})"))
}

fn ext_of(path: &Path) -> Option<String> {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
}

fn audio_tracks(format: &dyn FormatReader) -> Vec<(u32, usize, u32, f64)> {
    format
        .tracks()
        .iter()
        .filter_map(|t| {
            let a = t.codec_params.as_ref()?.audio()?;
            let rate = a.sample_rate.unwrap_or(0);
            let channels = a.channels.as_ref().map(|c| c.count()).unwrap_or(0);
            let duration = match (t.num_frames, rate) {
                (Some(n), r) if r > 0 => n as f64 / r as f64,
                _ => 0.0,
            };
            Some((t.id, channels, rate, duration))
        })
        .collect()
}

/// Lists the audio tracks of a file. Most files have one; BettrFTHR clips have a mix plus one
/// track per audio source.
pub fn probe(path: &Path) -> Result<Vec<TrackInfo>> {
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let ext = ext_of(path);
    let format = open(Box::new(file), ext.as_deref())?;
    let names = if matches!(ext.as_deref(), Some("mp4" | "m4a" | "mov")) {
        mp4_track_names(path).unwrap_or_default()
    } else {
        vec![]
    };
    let tracks: Vec<TrackInfo> = audio_tracks(format.as_ref())
        .into_iter()
        .enumerate()
        .map(|(i, (id, channels, rate, duration))| TrackInfo {
            id,
            name: names
                .iter()
                .find(|(tid, _)| *tid == id)
                .map(|(_, n)| n.clone())
                .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("SoundHandler"))
                .unwrap_or_else(|| if i == 0 { "Audio".into() } else { format!("Track {}", i + 1) }),
            channels,
            rate,
            duration,
        })
        .collect();
    if tracks.is_empty() {
        bail!("this file has no audio");
    }
    Ok(tracks)
}

/// Decodes one audio track (or the default one) of a file to 48 kHz stereo.
pub fn decode_file(path: &Path, track: Option<u32>) -> Result<Vec<f32>> {
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    decode(Box::new(file), ext_of(path).as_deref(), track)
}

/// Decodes an in-memory file (a market download).
pub fn decode_bytes(bytes: Vec<u8>, ext: Option<&str>) -> Result<Vec<f32>> {
    decode(Box::new(std::io::Cursor::new(bytes)), ext, None)
}

fn decode(source: Box<dyn MediaSource>, ext: Option<&str>, track: Option<u32>) -> Result<Vec<f32>> {
    let mut format = open(source, ext)?;
    let track = match track {
        Some(id) => format.tracks().iter().find(|t| t.id == id).ok_or_else(|| anyhow!("track {id} not found"))?,
        None => format.default_track(TrackType::Audio).ok_or_else(|| anyhow!("this file has no audio"))?,
    };
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| anyhow!("not an audio track"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| anyhow!("unsupported audio codec ({e})"))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut scratch: Vec<f32> = Vec::new();
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(0);
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => bail!("read error: {e}"),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                let spec = buf.spec();
                rate = spec.rate();
                let ch = spec.channels().count();
                if channels != 0 && ch != channels && !samples.is_empty() {
                    continue; // mid-stream channel change: skip rather than corrupt
                }
                channels = ch;
                scratch.resize(buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut scratch);
                samples.extend_from_slice(&scratch);
                if rate > 0 && samples.len() as f64 / channels.max(1) as f64 / rate as f64 > MAX_SECONDS {
                    bail!("longer than {} minutes", MAX_SECONDS / 60.0);
                }
            }
            Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => continue,
            Err(e) => bail!("decode error: {e}"),
        }
    }
    if samples.is_empty() || channels == 0 || rate == 0 {
        bail!("no audio could be decoded");
    }
    let stereo = pcm::to_stereo(&samples, channels);
    drop(samples);
    Ok(resample::sinc(&stereo, 2, rate, RATE))
}

// ---------------------------------------------------------------------------------------
// MP4 track names (handler names). Symphonia does not expose them; BettrFTHR writes the audio
// source name ("Mix", "Discord", "Microphone") there.

fn mp4_track_names(path: &Path) -> Result<Vec<(u32, String)>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut pos = 0u64;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos))?;
        let mut hdr = [0u8; 16];
        f.read_exact(&mut hdr[..8])?;
        let mut size = u32::from_be_bytes(hdr[0..4].try_into()?) as u64;
        let kind: [u8; 4] = hdr[4..8].try_into()?;
        let mut header = 8;
        if size == 1 {
            f.read_exact(&mut hdr[8..16])?;
            size = u64::from_be_bytes(hdr[8..16].try_into()?);
            header = 16;
        } else if size == 0 {
            size = len - pos;
        }
        if size < header {
            break;
        }
        if &kind == b"moov" {
            anyhow::ensure!(size < 64 << 20, "moov too large");
            let mut moov = vec![0u8; (size - header) as usize];
            f.read_exact(&mut moov)?;
            return Ok(children(&moov)
                .filter(|(k, _)| k == b"trak")
                .filter_map(|(_, trak)| {
                    let id = children(trak).find(|(k, _)| k == b"tkhd").and_then(|(_, b)| tkhd_id(b))?;
                    let mdia = children(trak).find(|(k, _)| k == b"mdia")?.1;
                    let hdlr = children(mdia).find(|(k, _)| k == b"hdlr")?.1;
                    Some((id, hdlr_name(hdlr)?))
                })
                .collect());
        }
        pos += size;
    }
    Ok(vec![])
}

/// Iterates the child boxes of a box body.
fn children(body: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        if pos + 8 > body.len() {
            return None;
        }
        let size = u32::from_be_bytes(body[pos..pos + 4].try_into().ok()?) as usize;
        let kind: [u8; 4] = body[pos + 4..pos + 8].try_into().ok()?;
        let (start, end) = if size == 1 {
            let big = u64::from_be_bytes(body.get(pos + 8..pos + 16)?.try_into().ok()?) as usize;
            (pos + 16, pos + big)
        } else if size == 0 {
            (pos + 8, body.len())
        } else {
            (pos + 8, pos + size)
        };
        if end > body.len() || end < start {
            return None;
        }
        pos = end;
        Some((kind, &body[start..end]))
    })
}

fn tkhd_id(b: &[u8]) -> Option<u32> {
    let at = if *b.first()? == 1 { 4 + 16 } else { 4 + 8 };
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn hdlr_name(b: &[u8]) -> Option<String> {
    // version/flags(4) pre_defined(4) handler_type(4) reserved(12) name
    if b.get(8..12)? != b"soun" {
        return None;
    }
    let raw = b.get(24..)?;
    // Plain C string, or (QuickTime style) a length-prefixed Pascal string.
    let raw = match raw.first() {
        Some(&n) if n as usize == raw.len() - 1 && n > 0 && !raw[1..].contains(&0) => &raw[1..],
        _ => raw,
    };
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    Some(String::from_utf8_lossy(&raw[..end]).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_wav_bytes_to_48k_stereo() {
        // 0.1 s mono 22.05 kHz WAV.
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let spec = hound::WavSpec { channels: 1, sample_rate: 22_050, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
            let mut w = hound::WavWriter::new(&mut buf, spec).unwrap();
            for i in 0..2205 {
                w.write_sample(((i as f32 * 0.1).sin() * 10_000.0) as i16).unwrap();
            }
            w.finalize().unwrap();
        }
        let out = decode_bytes(buf.into_inner(), Some("wav")).unwrap();
        assert_eq!(out.len(), 4800 * 2);
        assert!(out.iter().any(|s| s.abs() > 0.2));
    }

    #[test]
    fn reads_bettrfthr_track_names_if_available() {
        // Uses a real clip when one is lying around (developer machines); otherwise skipped.
        let Some(dir) = std::env::var_os("BOARDER_TEST_CLIP") else { return };
        let tracks = probe(Path::new(&dir)).unwrap();
        assert!(tracks.len() >= 1);
        eprintln!("{tracks:?}");
        let last = tracks.last().unwrap();
        let t = std::time::Instant::now();
        let pcm = decode_file(Path::new(&dir), Some(last.id)).unwrap();
        eprintln!("decoded {} in {:?}", last.name, t.elapsed());
        assert!((pcm.len() as f64 / 2.0 / 48_000.0 - last.duration).abs() < 0.2);
    }
}
