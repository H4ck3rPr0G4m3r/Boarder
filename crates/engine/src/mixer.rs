//! The real-time side: voices, players, the mic reader and the per-output graph.
//!
//! Everything here runs inside device callbacks. Steady state never locks or allocates:
//! commands arrive over lock-free rings, finished voices leave over another ring so their
//! memory is freed elsewhere.

use crate::resample::Hermite;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// Internal mix rate. Sounds are stored at this rate; devices that differ are resampled.
pub const RATE: u32 = 48_000;
/// Fade used for stops and restarts, so cutting a sound never clicks (5 ms).
const FADE: u32 = RATE / 200;
/// Most voices one output plays at once; the oldest is dropped beyond this.
pub const MAX_VOICES: usize = 32;
/// Key reserved for previews (market, trim editor). Previews only reach the monitor.
pub const PREVIEW_KEY: u64 = u64::MAX;
/// Key reserved for UI cues (board switch blip). Monitor only.
pub const CUE_KEY: u64 = u64::MAX - 1;

#[derive(Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed)
    }
    /// Raises the stored value to at least `v` (peak hold).
    pub fn raise(&self, v: f32) {
        let _ = self.0.try_update(Relaxed, Relaxed, |cur| (v > f32::from_bits(cur)).then_some(v.to_bits()));
    }
    /// Returns the value and resets it to zero.
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Relaxed))
    }
}

/// Volumes, written by the control side, read every block.
pub struct Params {
    pub mic_gain: AtomicF32,
    pub call_sounds: AtomicF32,
    pub monitor: AtomicF32,
    pub mic_muted: AtomicBool,
    /// Push-to-talk done by Boarder: the mic only passes while `mic_open` is set.
    pub mic_gate: AtomicBool,
    pub mic_open: AtomicBool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            mic_gain: AtomicF32::new(1.0),
            call_sounds: AtomicF32::new(0.8),
            monitor: AtomicF32::new(0.6),
            mic_muted: AtomicBool::new(false),
            mic_gate: AtomicBool::new(false),
            mic_open: AtomicBool::new(false),
        }
    }
}

/// Peak meters (max since last read).
#[derive(Default)]
pub struct Meters {
    pub mic: AtomicF32,
    pub call: AtomicF32,
    pub monitor: AtomicF32,
}

/// What one output is playing, readable from any thread (slightly stale is fine).
pub struct Playing {
    keys: [AtomicU64; MAX_VOICES],
    progress: [AtomicF32; MAX_VOICES],
    len: AtomicUsize,
    /// Voices that are real sounds (not previews or cues).
    sounds: AtomicUsize,
}

impl Default for Playing {
    fn default() -> Self {
        Self {
            keys: std::array::from_fn(|_| AtomicU64::new(0)),
            progress: std::array::from_fn(|_| AtomicF32::new(0.0)),
            len: AtomicUsize::new(0),
            sounds: AtomicUsize::new(0),
        }
    }
}

impl Playing {
    pub fn snapshot(&self, out: &mut Vec<(u64, f32)>) {
        let n = self.len.load(Relaxed).min(MAX_VOICES);
        for i in 0..n {
            let k = self.keys[i].load(Relaxed);
            if k != 0 {
                out.push((k, self.progress[i].get()));
            }
        }
    }
    pub fn sounds(&self) -> usize {
        self.sounds.load(Relaxed)
    }
    pub fn clear(&self) {
        self.len.store(0, Relaxed);
        self.sounds.store(0, Relaxed);
    }
}

/// One playing sound. The first part (`head`) is in memory; long sounds continue from `tail`,
/// a ring filled by a streaming thread.
pub struct Voice {
    pub key: u64,
    head: Arc<[i16]>,
    total: usize,
    tail: Option<rtrb::Consumer<i16>>,
    pos: usize,
    gain: f32,
    fade: u32,
}

impl Voice {
    pub fn new(key: u64, head: Arc<[i16]>, total: usize, tail: Option<rtrb::Consumer<i16>>, gain: f32) -> Box<Self> {
        Box::new(Self { key, head, total, tail, pos: 0, gain, fade: 0 })
    }

    fn is_sound(&self) -> bool {
        self.key != PREVIEW_KEY && self.key != CUE_KEY
    }

    fn start_fade(&mut self) {
        if self.fade == 0 {
            self.fade = FADE;
        }
    }

    /// Adds this voice into `out` (stereo). Returns false once it has finished.
    fn mix(&mut self, out: &mut [f32], gain: f32) -> bool {
        let head_frames = self.head.len() / 2;
        let amp = self.gain * gain / 32768.0;
        for frame in out.chunks_exact_mut(2) {
            if self.pos >= self.total {
                return false;
            }
            let (l, r) = if self.pos < head_frames {
                (self.head[self.pos * 2], self.head[self.pos * 2 + 1])
            } else if let Some(tail) = &mut self.tail {
                if tail.slots() >= 2 {
                    (tail.pop().unwrap_or(0), tail.pop().unwrap_or(0))
                } else if tail.is_abandoned() {
                    return false; // streamer gave up (file gone): end quietly
                } else {
                    continue; // streamer behind: wait without advancing
                }
            } else {
                return false;
            };
            let mut a = amp;
            if self.fade > 0 {
                a *= self.fade as f32 / FADE as f32;
                self.fade -= 1;
                if self.fade == 0 {
                    return false;
                }
            }
            frame[0] += l as f32 * a;
            frame[1] += r as f32 * a;
            self.pos += 1;
        }
        true
    }
}

pub enum Cmd {
    Play(Box<Voice>),
    Stop(u64),
    /// Stops every real sound (previews and cues keep going).
    StopAll,
}

/// Mixes the voices of one output.
pub struct Player {
    voices: Vec<Box<Voice>>,
    cmds: rtrb::Consumer<Cmd>,
    trash: rtrb::Producer<Box<Voice>>,
    playing: Arc<Playing>,
}

impl Player {
    pub fn new(cmds: rtrb::Consumer<Cmd>, trash: rtrb::Producer<Box<Voice>>, playing: Arc<Playing>) -> Self {
        playing.clear();
        Self { voices: Vec::with_capacity(MAX_VOICES), cmds, trash, playing }
    }

    fn discard(&mut self, v: Box<Voice>) {
        // Freed on the control thread; if that ring is full, drop here (rare, still correct).
        let _ = self.trash.push(v);
    }

    fn apply_commands(&mut self) {
        while let Ok(cmd) = self.cmds.pop() {
            match cmd {
                Cmd::Play(v) => {
                    // Same key again restarts: fade the old one out, start the new one.
                    for o in self.voices.iter_mut().filter(|o| o.key == v.key) {
                        o.start_fade();
                    }
                    if self.voices.len() == MAX_VOICES {
                        let old = self.voices.remove(0);
                        self.discard(old);
                    }
                    self.voices.push(v);
                }
                Cmd::Stop(key) => self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.start_fade()),
                Cmd::StopAll => self.voices.iter_mut().filter(|v| v.is_sound()).for_each(|v| v.start_fade()),
            }
        }
    }

    pub fn mix(&mut self, out: &mut [f32], gain: f32) {
        self.apply_commands();
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].mix(out, gain) {
                i += 1;
            } else {
                let v = self.voices.swap_remove(i);
                self.discard(v);
            }
        }
        let mut sounds = 0;
        for (i, v) in self.voices.iter().enumerate() {
            self.playing.keys[i].store(v.key, Relaxed);
            self.playing.progress[i].set(if v.total == 0 { 1.0 } else { v.pos as f32 / v.total as f32 });
            sounds += v.is_sound() as usize;
        }
        self.playing.len.store(self.voices.len(), Relaxed);
        self.playing.sounds.store(sounds, Relaxed);
    }
}

/// Where a freshly built mic stream hands its ring to the call output.
pub struct MicHandoff {
    pub slot: parking_lot::Mutex<Option<(rtrb::Consumer<f32>, u32)>>,
    pub fresh: AtomicBool,
    /// Largest number of frames the mic delivered in one callback (sets the buffer target).
    pub chunk: AtomicUsize,
}

impl Default for MicHandoff {
    fn default() -> Self {
        Self { slot: parking_lot::Mutex::new(None), fresh: AtomicBool::new(false), chunk: AtomicUsize::new(0) }
    }
}

/// Pulls mono mic samples (at the mic's own clock) into the call mix at 48 kHz.
///
/// The mic and the call output run on different hardware clocks. Instead of letting the ring
/// slowly fill (latency creeps up) or drain (periodic crackle), the resampling ratio is nudged
/// so the ring stays around its target fill.
pub struct MicReader {
    handoff: Arc<MicHandoff>,
    ring: Option<rtrb::Consumer<f32>>,
    rs: Hermite<1>,
    base_step: f64,
    fill_avg: f64,
    primed: bool,
    underrun: bool,
    mono: Vec<f32>,
    /// Gain applied at the end of the last block; changes ramp over one block (no clicks).
    gain: f32,
}

impl MicReader {
    pub fn new(handoff: Arc<MicHandoff>) -> Self {
        Self {
            handoff,
            ring: None,
            rs: Hermite::new(1.0, 512),
            base_step: 1.0,
            fill_avg: 0.0,
            primed: false,
            underrun: false,
            mono: vec![0.0; 4096],
            gain: 0.0,
        }
    }

    fn take_new_ring(&mut self) {
        if !self.handoff.fresh.load(Relaxed) {
            return;
        }
        // Never block the audio thread: if the control side holds the lock, try next block.
        if let Some(mut slot) = self.handoff.slot.try_lock() {
            if let Some((ring, rate)) = slot.take() {
                self.ring = Some(ring);
                self.base_step = rate as f64 / RATE as f64;
                self.rs = Hermite::new(self.base_step, 512);
                self.primed = false;
                self.fill_avg = 0.0;
            }
            self.handoff.fresh.store(false, Relaxed);
        }
    }

    /// Adds the mic into `out` (stereo, 48 kHz).
    pub fn mix(&mut self, out: &mut [f32], gain: f32) {
        // Oversized device blocks are processed in chunks that fit the scratch buffer.
        let max = self.mono.len() * 2;
        if max == 0 {
            return;
        }
        for chunk in out.chunks_mut(max) {
            self.mix_chunk(chunk, gain);
        }
    }

    fn mix_chunk(&mut self, out: &mut [f32], gain: f32) {
        self.take_new_ring();
        let Some(ring) = &mut self.ring else { return };
        if ring.is_abandoned() && ring.slots() == 0 {
            self.ring = None;
            return;
        }
        let frames = out.len() / 2;
        // Target: one mic callback + what this block consumes + 2 ms margin.
        let need = (frames as f64 * self.base_step).ceil();
        let target = self.handoff.chunk.load(Relaxed) as f64 + need + 0.002 * RATE as f64 * self.base_step;
        let avail = ring.slots() as f64;
        self.fill_avg = if self.fill_avg == 0.0 { avail } else { self.fill_avg * 0.98 + avail * 0.02 };

        if !self.primed {
            if avail < target {
                return;
            }
            self.primed = true;
            self.fill_avg = avail;
        }
        // Far too much buffered (a stall upstream): drop the excess at once.
        if avail > target * 4.0 {
            let drop = (avail - target) as usize;
            if let Ok(chunk) = ring.read_chunk(drop) {
                chunk.commit_all();
            }
            self.fill_avg = target;
        }
        let err = ((self.fill_avg - target) / target).clamp(-1.0, 4.0);
        self.rs.step = self.base_step * (1.0 + (err * 0.01).clamp(-0.005, 0.005));

        let mono = &mut self.mono[..frames];
        let underrun = &mut self.underrun;
        *underrun = false;
        self.rs.process(mono, |buf| {
            let n = ring.slots().min(buf.len());
            if n == 0 {
                *underrun = true;
                return 0;
            }
            if let Ok(chunk) = ring.read_chunk(n) {
                let (a, b) = chunk.as_slices();
                buf[..a.len()].copy_from_slice(a);
                buf[a.len()..a.len() + b.len()].copy_from_slice(b);
                chunk.commit_all();
            }
            n
        });
        if self.underrun {
            self.primed = false; // rebuild the cushion before continuing
        }
        let from = self.gain;
        let step = (gain - from) / frames.max(1) as f32;
        for (i, (frame, &s)) in out.chunks_exact_mut(2).zip(mono.iter()).enumerate() {
            let v = s * (from + step * (i + 1) as f32);
            frame[0] += v;
            frame[1] += v;
        }
        self.gain = gain;
    }
}

/// Soft limiter: transparent below 0.8, smoothly approaches 1.0 above it.
#[inline]
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) }
}

/// Everything one output device plays: the call output (mic + sounds) or the monitor.
pub struct OutputGraph {
    player: Player,
    mic: Option<MicReader>,
    params: Arc<Params>,
    meters: Arc<Meters>,
    is_call: bool,
    /// 48 kHz to device rate, when they differ.
    rs: Option<Hermite<2>>,
}

impl OutputGraph {
    pub fn new(
        player: Player,
        mic: Option<MicReader>,
        params: Arc<Params>,
        meters: Arc<Meters>,
        is_call: bool,
        device_rate: u32,
    ) -> Self {
        let rs = (device_rate != RATE).then(|| Hermite::new(RATE as f64 / device_rate as f64, 256));
        Self { player, mic, params, meters, is_call, rs }
    }

    /// Fills `out` (stereo, device rate).
    pub fn fill(&mut self, out: &mut [f32]) {
        let Self { player, mic, params, meters, is_call, rs } = self;
        let mut render = |buf: &mut [f32]| {
            buf.fill(0.0);
            let sound_gain = if *is_call { params.call_sounds.get() } else { params.monitor.get() };
            player.mix(buf, sound_gain);
            if let Some(mic) = mic.as_mut() {
                let closed = params.mic_gate.load(Relaxed) && !params.mic_open.load(Relaxed);
                let g = if params.mic_muted.load(Relaxed) || closed { 0.0 } else { params.mic_gain.get() };
                mic.mix(buf, g);
            }
            let mut peak = 0f32;
            for s in buf.iter_mut() {
                *s = soft_clip(*s);
                peak = peak.max(s.abs());
            }
            if *is_call { meters.call.raise(peak) } else { meters.monitor.raise(peak) }
            buf.len() / 2
        };
        match rs {
            None => {
                render(out);
            }
            Some(rs) => rs.process(out, render),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> (rtrb::Producer<Cmd>, Player, Arc<Playing>) {
        let (tx, rx) = rtrb::RingBuffer::new(16);
        let (trash, _t) = rtrb::RingBuffer::new(16);
        let playing = Arc::new(Playing::default());
        (tx, Player::new(rx, trash, playing.clone()), playing)
    }

    #[test]
    fn voice_plays_to_end_then_stops() {
        let (mut tx, mut p, playing) = player();
        let head: Arc<[i16]> = vec![16384i16; 200].into(); // 100 frames at half scale
        tx.push(Cmd::Play(Voice::new(7, head, 100, None, 1.0))).ok().unwrap();
        let mut out = vec![0f32; 2 * 60];
        p.mix(&mut out, 1.0);
        assert!((out[0] - 0.5).abs() < 1e-6);
        assert_eq!(playing.sounds(), 1);
        let mut out = vec![0f32; 2 * 60];
        p.mix(&mut out, 1.0);
        assert!((out[2 * 39] - 0.5).abs() < 1e-6, "frame 99 still plays");
        assert_eq!(out[2 * 40], 0.0, "frame 100 is past the end");
        assert_eq!(playing.sounds(), 0);
    }

    #[test]
    fn same_key_restarts_with_fade() {
        let (mut tx, mut p, playing) = player();
        let head: Arc<[i16]> = vec![1000i16; 2 * 48_000].into();
        tx.push(Cmd::Play(Voice::new(1, head.clone(), 48_000, None, 1.0))).ok().unwrap();
        let mut out = vec![0f32; 2 * 480];
        p.mix(&mut out, 1.0);
        tx.push(Cmd::Play(Voice::new(1, head, 48_000, None, 1.0))).ok().unwrap();
        p.mix(&mut out, 1.0);
        assert_eq!(playing.len.load(Relaxed), 1, "old voice faded out within one block");
    }

    #[test]
    fn stop_all_spares_previews() {
        let (mut tx, mut p, playing) = player();
        let head: Arc<[i16]> = vec![1000i16; 2 * 48_000].into();
        tx.push(Cmd::Play(Voice::new(3, head.clone(), 48_000, None, 1.0))).ok().unwrap();
        tx.push(Cmd::Play(Voice::new(PREVIEW_KEY, head, 48_000, None, 1.0))).ok().unwrap();
        let mut out = vec![0f32; 2 * 480];
        p.mix(&mut out, 1.0);
        tx.push(Cmd::StopAll).ok().unwrap();
        p.mix(&mut out, 1.0);
        let mut snap = vec![];
        playing.snapshot(&mut snap);
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].0, PREVIEW_KEY);
    }

    #[test]
    fn mic_drift_keeps_buffer_bounded() {
        // Mic runs 0.3% fast relative to the output; the reader must not let the ring grow.
        let handoff = Arc::new(MicHandoff::default());
        let (mut prod, cons) = rtrb::RingBuffer::<f32>::new(48_000);
        *handoff.slot.lock() = Some((cons, 48_000));
        handoff.fresh.store(true, Relaxed);
        handoff.chunk.store(480, Relaxed);
        let mut mic = MicReader::new(handoff);
        let mut out = vec![0f32; 2 * 480];
        let mut produced = 0.0f64;
        let mut max_fill = 0;
        for block in 0..6000 {
            // 60 s of 10 ms blocks; the mic delivers 481.44 samples per block on average.
            produced += 480.0 * 1.003;
            while produced >= 1.0 {
                let _ = prod.push(0.1);
                produced -= 1.0;
            }
            mic.mix(&mut out, 1.0);
            if block > 3000 {
                max_fill = max_fill.max(48_000 - prod.slots());
            }
        }
        assert!(max_fill < 2500, "ring stays near target, got {max_fill}");
    }
}
