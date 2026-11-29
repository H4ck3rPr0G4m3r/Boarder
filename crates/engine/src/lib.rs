//! Boarder's audio engine.
//!
//! ```text
//! mic ──► ring ──► (drift-corrected) ─┐
//!                                     ├─► call output (virtual cable)
//! sounds ──► voices ──────────────────┤
//!                                     └─► monitor output (headphones)
//! ```
//!
//! [`Engine`] is the control handle: routing, volumes, play/stop. The streams themselves are
//! owned by a supervisor thread (see [`devices`]). No Tauri dependency, so it can be tested
//! and driven on its own.

pub mod decode;
pub mod devices;
pub mod keys;
pub mod mixer;
pub mod pcm;
pub mod resample;

use crossbeam_channel::Sender;
use devices::{Msg, Routing, Status};
use mixer::{CUE_KEY, Cmd, MicHandoff, Meters, PREVIEW_KEY, Params, Playing, RATE, Voice};
use parking_lot::Mutex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::JoinHandle;
use std::time::Duration;

/// Sounds longer than this stream from disk after an in-memory head.
pub const STREAM_ABOVE_SECS: usize = 30;
/// In-memory head of a streamed sound.
const HEAD_SECS: usize = 3;
/// Ring between the streaming thread and a voice (per output): 2 s.
const TAIL_RING: usize = 2 * 2 * RATE as usize;

pub(crate) struct Shared {
    pub params: Arc<Params>,
    pub meters: Arc<Meters>,
    pub call_tx: Mutex<Option<rtrb::Producer<Cmd>>>,
    pub mon_tx: Mutex<Option<rtrb::Producer<Cmd>>>,
    pub call_playing: Arc<Playing>,
    pub mon_playing: Arc<Playing>,
    pub mic: Arc<MicHandoff>,
    pub trash: Mutex<Vec<rtrb::Consumer<Box<Voice>>>>,
    pub status: Mutex<Status>,
}

/// A sound ready to play: the in-memory head, and where the rest is on disk (long sounds).
#[derive(Clone)]
pub struct Clip {
    pub head: Arc<[i16]>,
    /// Total length in frames (head + streamed part).
    pub frames: usize,
    pub tail: Option<Tail>,
}

#[derive(Clone)]
pub struct Tail {
    pub path: PathBuf,
    pub from: usize,
    pub to: usize,
}

impl Clip {
    /// Loads frames `start..end` of a stored sound. Short ranges are read entirely; long ones
    /// keep the first few seconds in memory and stream the rest when played.
    pub fn load(path: &Path, start: usize, end: usize) -> anyhow::Result<Self> {
        let total = pcm::wav_frames(path)?;
        let end = end.min(total);
        let start = start.min(end);
        let len = end - start;
        if len <= STREAM_ABOVE_SECS * RATE as usize {
            let head: Arc<[i16]> = pcm::read_wav_range(path, start, end)?.into();
            return Ok(Self { frames: head.len() / 2, head, tail: None });
        }
        let head_end = start + HEAD_SECS * RATE as usize;
        let head: Arc<[i16]> = pcm::read_wav_range(path, start, head_end)?.into();
        Ok(Self { head, frames: len, tail: Some(Tail { path: path.to_path_buf(), from: head_end, to: end }) })
    }

    /// A clip from decoded audio (stereo f32), e.g. a market preview.
    pub fn from_f32(stereo: &[f32]) -> Self {
        let head: Arc<[i16]> = stereo.iter().map(|&s| pcm::to_i16(s)).collect::<Vec<_>>().into();
        Self { frames: head.len() / 2, head, tail: None }
    }

    pub fn seconds(&self) -> f64 {
        self.frames as f64 / RATE as f64
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Levels {
    pub mic: f32,
    pub call: f32,
    pub monitor: f32,
    /// (key, progress 0-1) of everything playing.
    pub playing: Vec<(u64, f32)>,
}

pub struct Engine {
    shared: Arc<Shared>,
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
    cue: Clip,
}

impl Engine {
    pub fn start(routing: Routing, on_status: impl Fn(&Status) + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            params: Arc::default(),
            meters: Arc::default(),
            call_tx: Mutex::new(None),
            mon_tx: Mutex::new(None),
            call_playing: Arc::default(),
            mon_playing: Arc::default(),
            mic: Arc::default(),
            trash: Mutex::new(Vec::new()),
            status: Mutex::new(Status::default()),
        });
        let (tx, rx) = crossbeam_channel::unbounded();
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("audio-supervisor".into())
            .spawn(move || devices::supervise(s, rx, routing, Box::new(on_status)))
            .expect("spawn audio supervisor");
        Self { shared, tx, thread: Some(thread), cue: Clip::from_f32(&cue_sound()) }
    }

    pub fn set_routing(&self, routing: Routing) {
        let _ = self.tx.send(Msg::Route(routing));
    }

    /// Linear gains: mic into the call, sounds into the call, everything on the monitor.
    pub fn set_volumes(&self, mic: f32, call_sounds: f32, monitor: f32) {
        self.shared.params.mic_gain.set(mic.clamp(0.0, 4.0));
        self.shared.params.call_sounds.set(call_sounds.clamp(0.0, 2.0));
        self.shared.params.monitor.set(monitor.clamp(0.0, 2.0));
    }

    pub fn set_mic_muted(&self, muted: bool) {
        self.shared.params.mic_muted.store(muted, Relaxed);
    }

    /// Boarder's own push-to-talk: with the gate on, the mic only reaches the call while
    /// [`Engine::set_mic_open`] says the key is held. Sounds are never gated.
    pub fn set_mic_gate(&self, on: bool) {
        self.shared.params.mic_gate.store(on, Relaxed);
    }

    pub fn set_mic_open(&self, open: bool) {
        self.shared.params.mic_open.store(open, Relaxed);
    }

    pub fn mic_muted(&self) -> bool {
        self.shared.params.mic_muted.load(Relaxed)
    }

    fn start_voice(&self, key: u64, clip: &Clip, gain: f32, call: bool, monitor: bool) {
        let mut producers = Vec::new();
        let mut voice = |tail_wanted: bool| {
            let tail = (tail_wanted && clip.tail.is_some()).then(|| {
                let (p, c) = rtrb::RingBuffer::new(TAIL_RING);
                producers.push(p);
                c
            });
            Cmd::Play(Voice::new(key, clip.head.clone(), clip.frames, tail, gain))
        };
        if call && self.shared.call_tx.lock().is_some() {
            devices::send(&self.shared.call_tx, voice(true));
        }
        if monitor && self.shared.mon_tx.lock().is_some() {
            devices::send(&self.shared.mon_tx, voice(true));
        }
        if let (Some(t), false) = (&clip.tail, producers.is_empty()) {
            stream_tail(t.clone(), producers);
        }
    }

    /// Plays a sound into the call and on the monitor. Playing the same `key` again restarts it.
    pub fn play(&self, key: u64, clip: &Clip, gain: f32) {
        self.start_voice(key, clip, gain, true, true);
    }

    /// Plays on the monitor only (never into the call), replacing any running preview.
    pub fn preview(&self, clip: &Clip, gain: f32) {
        self.start_voice(PREVIEW_KEY, clip, gain, false, true);
    }

    /// A short blip on the monitor (board switched).
    pub fn cue(&self) {
        self.start_voice(CUE_KEY, &self.cue.clone(), 0.5, false, true);
    }

    pub fn stop(&self, key: u64) {
        devices::send(&self.shared.call_tx, Cmd::Stop(key));
        devices::send(&self.shared.mon_tx, Cmd::Stop(key));
    }

    pub fn stop_preview(&self) {
        devices::send(&self.shared.mon_tx, Cmd::Stop(PREVIEW_KEY));
    }

    pub fn stop_all(&self) {
        devices::send(&self.shared.call_tx, Cmd::StopAll);
        devices::send(&self.shared.mon_tx, Cmd::StopAll);
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().clone()
    }

    /// Peak levels since the last call, and what is playing.
    pub fn levels(&self) -> Levels {
        let mut playing = Vec::new();
        self.shared.call_playing.snapshot(&mut playing);
        let mut mon = Vec::new();
        self.shared.mon_playing.snapshot(&mut mon);
        for (k, p) in mon {
            match playing.iter_mut().find(|(pk, _)| *pk == k) {
                Some(e) => e.1 = e.1.max(p),
                None => playing.push((k, p)),
            }
        }
        let m = &self.shared.meters;
        let muted = self.mic_muted();
        Levels {
            mic: if muted { 0.0 } else { m.mic.take() * self.shared.params.mic_gain.get() },
            call: m.call.take(),
            monitor: m.monitor.take(),
            playing,
        }
    }

    /// True while any real sound (not a preview) is playing on either output.
    pub fn sounds_playing(&self) -> bool {
        self.shared.call_playing.sounds() > 0 || self.shared.mon_playing.sounds() > 0
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Feeds the streamed part of a long sound to every output playing it.
fn stream_tail(t: Tail, mut outs: Vec<rtrb::Producer<i16>>) {
    let _ = std::thread::Builder::new().name("stream".into()).spawn(move || {
        let mut run = || -> anyhow::Result<()> {
            let mut r = hound::WavReader::open(&t.path)?;
            r.seek(t.from as u32)?;
            let mut left = (t.to - t.from) * 2;
            let mut samples = r.samples::<i16>();
            let mut buf = Vec::with_capacity(8192);
            while left > 0 {
                outs.retain(|p| !p.is_abandoned());
                if outs.is_empty() {
                    return Ok(()); // every voice stopped
                }
                let space = outs.iter().map(|p| p.slots()).min().unwrap_or(0);
                if space < 4096 {
                    std::thread::sleep(Duration::from_millis(15));
                    continue;
                }
                buf.clear();
                let n = space.min(8192).min(left) & !1;
                for _ in 0..n {
                    match samples.next() {
                        Some(s) => buf.push(s?),
                        None => {
                            left = 0;
                            break;
                        }
                    }
                }
                left = left.saturating_sub(buf.len());
                for p in &mut outs {
                    if let Ok(mut chunk) = p.write_chunk_uninit(buf.len()) {
                        let (a, b) = chunk.as_mut_slices();
                        for (dst, &src) in a.iter_mut().chain(b.iter_mut()).zip(&buf) {
                            dst.write(src);
                        }
                        unsafe { chunk.commit_all() };
                    }
                }
            }
            Ok(())
        };
        if let Err(e) = run() {
            tracing::warn!("streaming {} failed: {e:#}", t.path.display());
        }
    });
}

/// Two quick rising tones, -12 dBFS.
fn cue_sound() -> Vec<f32> {
    let mut out = Vec::new();
    for (hz, ms) in [(880.0f32, 45), (1320.0, 70)] {
        let n = RATE as usize * ms / 1000;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let env = (1.0 - i as f32 / n as f32).powi(2) * (i as f32 / 240.0).min(1.0);
            let s = (std::f32::consts::TAU * hz * t).sin() * 0.25 * env;
            out.push(s);
            out.push(s);
        }
    }
    out
}

/// Stable 64-bit key for a sound id (voices are keyed by number on the audio thread).
pub fn key_of(id: &str) -> u64 {
    // FNV-1a; never 0 (empty slot) or the reserved preview/cue keys.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in id.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h.clamp(1, CUE_KEY - 1)
}
