//! Resamplers.
//!
//! - [`Hermite`]: streaming 4-point Hermite interpolation with a ratio that may change between
//!   blocks. Used in real time (device rate conversion, mic drift correction). Cheap, no
//!   allocation after construction, good enough for voice and effects.
//! - [`sinc`]: offline windowed-sinc conversion for imported files, where quality matters more
//!   than speed.

/// Streaming resampler with `C` interleaved channels.
pub struct Hermite<const C: usize> {
    /// Input frames advanced per output frame (input rate / output rate). May be changed live.
    pub step: f64,
    frac: f64,
    hist: [[f32; C]; 4],
    buf: Vec<f32>,
    idx: usize,
    len: usize,
}

impl<const C: usize> Hermite<C> {
    pub fn new(step: f64, block_frames: usize) -> Self {
        Self { step, frac: 0.0, hist: [[0.0; C]; 4], buf: vec![0.0; block_frames * C], idx: 0, len: 0 }
    }

    #[inline]
    fn advance(&mut self, pull: &mut impl FnMut(&mut [f32]) -> usize) {
        if self.idx >= self.len {
            self.len = pull(&mut self.buf).min(self.buf.len() / C);
            self.idx = 0;
        }
        self.hist.rotate_left(1);
        if self.idx < self.len {
            let at = self.idx * C;
            self.hist[3].copy_from_slice(&self.buf[at..at + C]);
            self.idx += 1;
        } else {
            self.hist[3] = [0.0; C]; // source ran dry: silence
        }
    }

    /// Fills `out` (interleaved, `C` channels). `pull` fills a buffer with input frames and
    /// returns how many it wrote (0 when nothing is available).
    pub fn process(&mut self, out: &mut [f32], mut pull: impl FnMut(&mut [f32]) -> usize) {
        for frame in out.chunks_exact_mut(C) {
            while self.frac >= 1.0 {
                self.advance(&mut pull);
                self.frac -= 1.0;
            }
            let t = self.frac as f32;
            for (c, o) in frame.iter_mut().enumerate() {
                *o = hermite(self.hist[0][c], self.hist[1][c], self.hist[2][c], self.hist[3][c], t);
            }
            self.frac += self.step;
        }
    }
}

/// Interpolates between `x1` and `x2` at `t` in [0, 1).
#[inline]
fn hermite(x0: f32, x1: f32, x2: f32, x3: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x2 - x0);
    let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
    let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
    ((c3 * t + c2) * t + c1) * t + x1
}

/// Offline windowed-sinc resampling of interleaved audio.
pub fn sinc(input: &[f32], channels: usize, from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    const HALF: f64 = 24.0;
    let frames_in = input.len() / channels;
    let ratio = to as f64 / from as f64;
    let frames_out = ((frames_in as f64) * ratio).round() as usize;
    // Below the lower Nyquist, with a little headroom for the transition band.
    let cutoff = ratio.min(1.0) * 0.96;
    let half = (HALF / cutoff.min(1.0)).ceil() as isize;
    let mut out = vec![0f32; frames_out * channels];
    let mut acc = vec![0f64; channels];
    for n in 0..frames_out {
        let t = n as f64 / ratio;
        let center = t.floor() as isize;
        acc.iter_mut().for_each(|a| *a = 0.0);
        let mut wsum = 0.0;
        for k in (center - half + 1)..=(center + half) {
            if k < 0 || k as usize >= frames_in {
                continue;
            }
            let x = t - k as f64;
            let w = cutoff * sinc_fn(cutoff * x) * blackman(x / half as f64);
            wsum += w;
            let base = k as usize * channels;
            for c in 0..channels {
                acc[c] += input[base + c] as f64 * w;
            }
        }
        // Normalise by the actual kernel sum (exact DC gain, also at the edges).
        let norm = if wsum.abs() > 1e-9 { 1.0 / wsum } else { 0.0 };
        for c in 0..channels {
            out[n * channels + c] = (acc[c] * norm) as f32;
        }
    }
    out
}

#[inline]
fn sinc_fn(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let p = std::f64::consts::PI * x;
        p.sin() / p
    }
}

/// Blackman window over x in [-1, 1].
#[inline]
fn blackman(x: f64) -> f64 {
    if x.abs() >= 1.0 {
        return 0.0;
    }
    let p = std::f64::consts::PI * (x + 1.0);
    0.42 - 0.5 * p.cos() + 0.08 * (2.0 * p).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, secs: f64) -> Vec<f32> {
        (0..(rate as f64 * secs) as usize)
            .map(|i| (2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64).sin() as f32 * 0.5)
            .collect()
    }

    #[test]
    fn sinc_keeps_a_tone() {
        let x = tone(44_100, 1000.0, 0.5);
        let y = sinc(&x, 1, 44_100, 48_000);
        assert_eq!(y.len(), 24_000);
        let expect = tone(48_000, 1000.0, 0.5);
        let err = y[1000..23_000]
            .iter()
            .zip(&expect[1000..23_000])
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(err < 0.01, "max error {err}");
    }

    #[test]
    fn hermite_identity_ratio_is_a_delay() {
        let x = tone(48_000, 440.0, 0.1);
        let mut rs = Hermite::<1>::new(1.0, 64);
        let mut src = x.iter().copied();
        let mut out = vec![0f32; 2000];
        rs.process(&mut out, |buf| {
            let mut n = 0;
            for s in buf.iter_mut() {
                match src.next() {
                    Some(v) => {
                        *s = v;
                        n += 1
                    }
                    None => break,
                }
            }
            n
        });
        // Interpolation sits between hist[1] and hist[2]: a fixed delay of 3 frames.
        for i in 10..1990 {
            assert!((out[i] - x[i - 3]).abs() < 1e-6);
        }
    }
}
