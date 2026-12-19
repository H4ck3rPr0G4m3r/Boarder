//! Audio devices: enumeration, and the supervisor thread that owns the three streams
//! (mic in, call out to the virtual cable, monitor out to headphones).
//!
//! Streams that fail (unplugged device, driver reset, a panic in a callback) are rebuilt
//! automatically; the status is reported so the UI and tray can say what is wrong.

use crate::mixer::{Cmd, MAX_VOICES, MicReader, OutputGraph, Player};
use crate::Shared;
use anyhow::{Context, Result, anyhow, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use serde::{Deserialize, Serialize};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DeviceList {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

fn info(d: &cpal::Device) -> Option<DeviceInfo> {
    Some(DeviceInfo { id: d.id().ok()?.to_string(), name: d.to_string() })
}

pub fn list_devices() -> DeviceList {
    let host = cpal::default_host();
    let mut list = DeviceList {
        inputs: host.input_devices().map(|it| it.filter_map(|d| info(&d)).collect()).unwrap_or_default(),
        outputs: host.output_devices().map(|it| it.filter_map(|d| info(&d)).collect()).unwrap_or_default(),
        default_input: host.default_input_device().and_then(|d| d.id().ok()).map(|i| i.to_string()),
        default_output: host.default_output_device().and_then(|d| d.id().ok()).map(|i| i.to_string()),
    };
    list.inputs.sort_by_key(|d| d.name.to_lowercase());
    list.outputs.sort_by_key(|d| d.name.to_lowercase());
    list
}

/// Which devices to use. `None` for mic/monitor means the Windows default device; `None` for
/// the call output means "not set up" (no virtual cable chosen yet).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Routing {
    pub mic: Option<String>,
    pub mic_enabled: bool,
    pub call: Option<String>,
    pub monitor: Option<String>,
    pub monitor_enabled: bool,
}

impl Default for Routing {
    fn default() -> Self {
        Self { mic: None, mic_enabled: true, call: None, monitor: None, monitor_enabled: true }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DevState {
    #[default]
    Off,
    Ok,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DeviceStatus {
    pub state: DevState,
    pub name: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub mic: DeviceStatus,
    pub call: DeviceStatus,
    pub monitor: DeviceStatus,
}

impl Status {
    pub fn any_error(&self) -> bool {
        [&self.mic, &self.call, &self.monitor].iter().any(|d| d.state == DevState::Error)
    }
}

pub(crate) enum Msg {
    Route(Routing),
    Quit,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Call,
    Monitor,
    Mic,
}

struct Slot {
    role: Role,
    stream: Option<cpal::Stream>,
    failed: Arc<AtomicBool>,
    last_try: Option<Instant>,
}

pub(crate) fn supervise(shared: Arc<Shared>, rx: Receiver<Msg>, mut routing: Routing, on_status: Box<dyn Fn(&Status) + Send>) {
    let mut slots: Vec<Slot> = [Role::Call, Role::Monitor, Role::Mic]
        .into_iter()
        .map(|role| Slot { role, stream: None, failed: Arc::default(), last_try: None })
        .collect();
    let mut dirty = [true; 3];
    let mut reported: Option<Status> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok(Msg::Route(r)) => {
                dirty[0] |= r.call != routing.call;
                dirty[1] |= r.monitor != routing.monitor || r.monitor_enabled != routing.monitor_enabled;
                dirty[2] |= r.mic != routing.mic || r.mic_enabled != routing.mic_enabled;
                routing = r;
            }
            Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // Finished voices come back here to be freed off the audio thread.
        for t in shared.trash.lock().iter_mut() {
            while t.pop().is_ok() {}
        }
        shared.trash.lock().retain(|t| !t.is_abandoned() || t.slots() > 0);

        for i in 0..slots.len() {
            let slot = &mut slots[i];
            let failed = slot.failed.swap(false, Relaxed);
            let (wanted, device) = match slot.role {
                Role::Call => (routing.call.is_some(), routing.call.clone()),
                Role::Monitor => (routing.monitor_enabled, routing.monitor.clone()),
                Role::Mic => (routing.mic_enabled, routing.mic.clone()),
            };
            let retry = wanted
                && slot.stream.is_none()
                && slot.last_try.is_none_or(|t| t.elapsed() > Duration::from_secs(2));
            if !(dirty[i] || failed || retry) {
                continue;
            }
            dirty[i] = false;
            if failed {
                tracing::warn!("rebuilding stream {} after a failure", i);
            }
            // Old stream first: its callback owns the old rings.
            slot.stream = None;
            // The stream is gone: nothing can be playing, whatever happens next.
            match slot.role {
                Role::Call => reset_output(&shared.call_tx, &shared.call_playing),
                Role::Monitor => reset_output(&shared.mon_tx, &shared.mon_playing),
                Role::Mic => {}
            }
            let new_status = if !wanted {
                DeviceStatus::default()
            } else {
                slot.last_try = Some(Instant::now());
                let res = match slot.role {
                    Role::Call => build_output(device.as_deref(), true, &shared, slot.failed.clone()),
                    Role::Monitor => build_output(device.as_deref(), false, &shared, slot.failed.clone()),
                    Role::Mic => build_input(device.as_deref(), &shared, slot.failed.clone()),
                };
                match res {
                    Ok((stream, name)) => {
                        slot.stream = Some(stream);
                        DeviceStatus { state: DevState::Ok, name: Some(name), error: None }
                    }
                    Err(e) => {
                        tracing::warn!("stream failed: {e:#}");
                        DeviceStatus { state: DevState::Error, name: device_name(device.as_deref(), slot.role), error: Some(friendly(&e)) }
                    }
                }
            };
            // A new call output has a new mic reader, which needs a fresh mic ring.
            if slot.role == Role::Call && new_status.state == DevState::Ok {
                dirty[2] = true;
            }
            let mut st = shared.status.lock();
            match slot.role {
                Role::Call => st.call = new_status,
                Role::Monitor => st.monitor = new_status,
                Role::Mic => st.mic = new_status,
            }
        }
        let now = shared.status.lock().clone();
        if reported.as_ref() != Some(&now) {
            on_status(&now);
            reported = Some(now);
        }
    }
    // Streams drop here, on the thread that made them.
}

fn friendly(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    if s.contains("not found") || s.contains("not available") || s.contains("NotAvailable") {
        "Device not found. Is it unplugged or disabled?".into()
    } else if s.contains("busy") || s.contains("Busy") {
        "Device is busy (another app may be using it exclusively).".into()
    } else {
        s
    }
}

fn device_name(id: Option<&str>, role: Role) -> Option<String> {
    let host = cpal::default_host();
    let dev = match id {
        Some(id) => id.parse::<cpal::DeviceId>().ok().and_then(|i| host.device_by_id(&i)),
        None if role == Role::Mic => host.default_input_device(),
        None => host.default_output_device(),
    }?;
    Some(dev.to_string())
}

fn find(id: Option<&str>, input: bool) -> Result<cpal::Device> {
    let host = cpal::default_host();
    match id {
        Some(id) => {
            let parsed = id.parse::<cpal::DeviceId>().map_err(|e| anyhow!("bad device id: {e}"))?;
            host.device_by_id(&parsed).ok_or_else(|| anyhow!("device not found"))
        }
        None if input => host.default_input_device().ok_or_else(|| anyhow!("no microphone found")),
        None => host.default_output_device().ok_or_else(|| anyhow!("no playback device found")),
    }
}

fn build_output(id: Option<&str>, is_call: bool, shared: &Arc<Shared>, failed: Arc<AtomicBool>) -> Result<(cpal::Stream, String)> {
    let dev = find(id, false)?;
    let name = dev.to_string();
    let sup = dev.default_output_config().context("read device format")?;
    let format = sup.sample_format();
    let cfg: cpal::StreamConfig = sup.config();

    let (tx, rx) = rtrb::RingBuffer::<Cmd>::new(128);
    let (trash_tx, trash_rx) = rtrb::RingBuffer::new(MAX_VOICES * 2);
    let playing = if is_call { shared.call_playing.clone() } else { shared.mon_playing.clone() };
    let player = Player::new(rx, trash_tx, playing);
    let mic = is_call.then(|| MicReader::new(shared.mic.clone()));
    let graph = OutputGraph::new(player, mic, shared.params.clone(), shared.meters.clone(), is_call, cfg.sample_rate);

    let stream = match format {
        SampleFormat::F32 => out_stream::<f32>(&dev, cfg, graph, failed),
        SampleFormat::I16 => out_stream::<i16>(&dev, cfg, graph, failed),
        SampleFormat::I32 => out_stream::<i32>(&dev, cfg, graph, failed),
        SampleFormat::U16 => out_stream::<u16>(&dev, cfg, graph, failed),
        f => bail!("unsupported sample format {f}"),
    }?;
    stream.play().context("start playback")?;
    *(if is_call { &shared.call_tx } else { &shared.mon_tx }).lock() = Some(tx);
    shared.trash.lock().push(trash_rx);
    Ok((stream, name))
}

fn out_stream<T>(dev: &cpal::Device, cfg: cpal::StreamConfig, mut graph: OutputGraph, failed: Arc<AtomicBool>) -> Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let ch = cfg.channels as usize;
    let mut scratch = vec![0f32; 16_384];
    let mut dead = false;
    let f2 = failed.clone();
    Ok(dev.build_output_stream::<T, _, _>(
        cfg,
        move |data: &mut [T], _| {
            let frames = data.len() / ch;
            if scratch.len() < frames * 2 {
                scratch.resize(frames * 2, 0.0); // only if a device asks for >170 ms at once
            }
            let buf = &mut scratch[..frames * 2];
            if !dead && catch_unwind(AssertUnwindSafe(|| graph.fill(buf))).is_err() {
                dead = true; // silence until the supervisor rebuilds this stream
                failed.store(true, Relaxed);
            }
            if dead {
                buf.fill(0.0);
            }
            for (f, out) in data.chunks_exact_mut(ch).enumerate() {
                let (l, r) = (buf[f * 2], buf[f * 2 + 1]);
                if ch == 1 {
                    out[0] = T::from_sample((l + r) * 0.5);
                } else {
                    out[0] = T::from_sample(l);
                    out[1] = T::from_sample(r);
                    for o in &mut out[2..] {
                        *o = T::EQUILIBRIUM;
                    }
                }
            }
        },
        move |e| on_error(e, &f2),
        Some(Duration::from_secs(3)),
    )?)
}

fn on_error(e: cpal::Error, failed: &AtomicBool) {
    match e.kind() {
        // The default-device stream followed the new default by itself.
        cpal::ErrorKind::DeviceChanged => return,
        // A glitch (often right at startup); the stream keeps running.
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => {
            tracing::debug!("stream: {e}");
            return;
        }
        _ => {}
    }
    tracing::warn!("stream error: {e}");
    failed.store(true, Relaxed);
}

fn build_input(id: Option<&str>, shared: &Arc<Shared>, failed: Arc<AtomicBool>) -> Result<(cpal::Stream, String)> {
    let dev = find(id, true)?;
    let name = dev.to_string();
    let sup = dev.default_input_config().context("read microphone format")?;
    let format = sup.sample_format();
    let cfg: cpal::StreamConfig = sup.config();
    let rate = cfg.sample_rate;
    let (prod, cons) = rtrb::RingBuffer::<f32>::new(rate as usize); // 1 s
    shared.mic.chunk.store(0, Relaxed);
    let stream = match format {
        SampleFormat::F32 => in_stream::<f32>(&dev, cfg, prod, shared.clone(), failed),
        SampleFormat::I16 => in_stream::<i16>(&dev, cfg, prod, shared.clone(), failed),
        SampleFormat::I32 => in_stream::<i32>(&dev, cfg, prod, shared.clone(), failed),
        SampleFormat::U16 => in_stream::<u16>(&dev, cfg, prod, shared.clone(), failed),
        f => bail!("unsupported sample format {f}"),
    }?;
    *shared.mic.slot.lock() = Some((cons, rate));
    shared.mic.fresh.store(true, Relaxed);
    stream.play().context("start microphone")?;
    Ok((stream, name))
}

fn in_stream<T>(
    dev: &cpal::Device,
    cfg: cpal::StreamConfig,
    mut prod: rtrb::Producer<f32>,
    shared: Arc<Shared>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let ch = cfg.channels as usize;
    let f2 = failed.clone();
    let mut dead = false;
    Ok(dev.build_input_stream::<T, _, _>(
        cfg,
        move |data: &[T], _| {
            if dead {
                return;
            }
            let ok = catch_unwind(AssertUnwindSafe(|| {
                let frames = data.len() / ch;
                shared.mic.chunk.fetch_max(frames, Relaxed);
                let mut peak = 0f32;
                let scale = 1.0 / ch as f32;
                for frame in data.chunks_exact(ch) {
                    let s = frame.iter().map(|&x| x.to_sample::<f32>()).sum::<f32>() * scale;
                    peak = peak.max(s.abs());
                    let _ = prod.push(s); // full ring (call output stopped): drop
                }
                shared.meters.mic.raise(peak);
            }))
            .is_ok();
            if !ok {
                dead = true;
                failed.store(true, Relaxed);
            }
        },
        move |e| on_error(e, &f2),
        Some(Duration::from_secs(3)),
    )?)
}

/// Sends a command to one output, if it is running.
/// State reset for an output whose stream was dropped: forget the dead command ring and
/// anything shown as playing, so a vanished device cannot leave sounds (or PTT) stuck.
fn reset_output(tx: &parking_lot::Mutex<Option<rtrb::Producer<Cmd>>>, playing: &crate::mixer::Playing) {
    *tx.lock() = None;
    playing.clear();
}

pub(crate) fn send(slot: &parking_lot::Mutex<Option<rtrb::Producer<Cmd>>>, cmd: Cmd) -> bool {
    match slot.lock().as_mut() {
        Some(tx) => tx.push(cmd).is_ok(),
        None => false,
    }
}

#[cfg(test)]
mod reset_tests {
    use super::*;

    #[test]
    fn lost_output_clears_tx_and_playing() {
        let (tx, _rx) = rtrb::RingBuffer::<Cmd>::new(4);
        let slot = parking_lot::Mutex::new(Some(tx));
        let playing = crate::mixer::Playing::default();
        reset_output(&slot, &playing);
        assert!(slot.lock().is_none());
        assert_eq!(playing.sounds(), 0);
        assert!(!send(&slot, Cmd::StopAll));
    }
}
