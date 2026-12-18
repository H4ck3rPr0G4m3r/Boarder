//! What Boarder remembers: settings, the sound library and the boards. Plain JSON files in
//! `%APPDATA%\dev.boarder.app\`, written atomically.

use boarder_engine::devices::Routing;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalKeys {
    pub stop_all: Option<String>,
    pub next_board: Option<String>,
    pub prev_board: Option<String>,
    pub mic_mute: Option<String>,
}

impl Default for GlobalKeys {
    fn default() -> Self {
        Self {
            stop_all: Some("Pause".into()),
            next_board: Some("Ctrl+Alt+PageDown".into()),
            prev_board: Some("Ctrl+Alt+PageUp".into()),
            mic_mute: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PttMode {
    /// Boarder presses the voice app's push-to-talk key while a sound plays. Works with
    /// Discord; games with kernel anti-cheat (Valorant) ignore simulated input.
    #[default]
    Press,
    /// The voice app runs on open mic / voice activity; Boarder passes the real mic only
    /// while the key is physically held. Sounds always go through. Works in every game.
    Gate,
    /// The voice app keeps its own push-to-talk. A sound key queues the sound; the next
    /// physical press of the push-to-talk key plays it. Nothing is simulated, so it works in
    /// every game.
    Queue,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub routing: Routing,
    /// Linear gains (1.0 = unchanged).
    pub mic_volume: f32,
    pub call_volume: f32,
    pub monitor_volume: f32,
    pub keys: GlobalKeys,
    /// Push-to-talk support (see [`PttMode`]).
    pub ptt_enabled: bool,
    pub ptt_mode: PttMode,
    pub ptt_key: Option<String>,
    /// Personal Freesound API key (overrides the built-in one).
    pub freesound_key: Option<String>,
    pub start_with_windows: bool,
    /// Blip on the headphones when the live board changes.
    pub board_cue: bool,
    pub setup_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            routing: Routing::default(),
            mic_volume: 1.0,
            call_volume: 0.8,
            monitor_volume: 0.6,
            keys: GlobalKeys::default(),
            ptt_enabled: false,
            ptt_mode: PttMode::Press,
            ptt_key: None,
            freesound_key: None,
            start_with_windows: true,
            board_cue: true,
            setup_done: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    /// "file", "clip" (multi-track video), "myinstants" or "freesound".
    pub kind: String,
    pub url: Option<String>,
    pub author: Option<String>,
    pub license: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sound {
    pub id: String,
    pub name: String,
    /// File name inside the sounds folder.
    pub file: String,
    /// Length of the stored file, seconds.
    pub duration: f64,
    /// Trim, seconds (non-destructive).
    pub start: f64,
    pub end: f64,
    /// Linear gain on top of normalization.
    pub volume: f32,
    pub normalize: bool,
    /// Normalization gain for the trimmed range, dB.
    pub norm_db: f32,
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub added: u64,
}

impl Sound {
    pub fn gain(&self) -> f32 {
        let n = if self.normalize { boarder_engine::pcm::db_to_gain(self.norm_db) } else { 1.0 };
        self.volume * n
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub id: String,
    pub name: String,
    /// Sound ids in pad order.
    pub pads: Vec<String>,
    /// Hotkey ("Alt+2") to sound id.
    pub keys: BTreeMap<String, String>,
    /// Lowercase executable names that make this board live when in the foreground.
    pub games: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Boards {
    pub boards: Vec<Board>,
    pub live: String,
}

impl Default for Boards {
    fn default() -> Self {
        let main = Board { id: new_id(), name: "Main".into(), ..Default::default() };
        Self { live: main.id.clone(), boards: vec![main] }
    }
}

impl Boards {
    pub fn get(&self, id: &str) -> Option<&Board> {
        self.boards.iter().find(|b| b.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Board> {
        self.boards.iter_mut().find(|b| b.id == id)
    }
    pub fn live(&self) -> &Board {
        self.get(&self.live).unwrap_or(&self.boards[0])
    }
    /// Keeps the invariants: at least one board, `live` points at an existing one.
    pub fn repair(&mut self) {
        if self.boards.is_empty() {
            *self = Self::default();
        }
        if self.get(&self.live).is_none() {
            self.live = self.boards[0].id.clone();
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub sounds: Vec<Sound>,
}

pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            tracing::error!("{} is unreadable ({e}); keeping a backup and starting fresh", path.display());
            let _ = std::fs::copy(path, path.with_extension(format!("json.bad-{}", now_secs())));
            T::default()
        }),
        Err(_) => T::default(),
    }
}

/// Saves are serialized so two threads never write the same temp file at once.
static SAVE_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub fn save<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec_pretty(value)?;
    let _guard = SAVE_LOCK.lock();
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Short random id (time + counter + process entropy), good enough for local records.
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    let n = N.fetch_add(1, Ordering::Relaxed);
    let x = t ^ n.wrapping_mul(0x9E3779B97F4A7C15) ^ ((std::process::id() as u64) << 40);
    format!("{:012x}", x & 0xffff_ffff_ffff)
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A sound name from a file name or market title: trimmed, short, never empty.
pub fn clean_name(s: &str) -> String {
    let s = s.trim();
    let s: String = s.chars().take(48).collect();
    if s.is_empty() { "Untitled".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_saves_stay_valid() {
        let dir = std::env::temp_dir().join(format!("boarder-save-{}", new_id()));
        let path = dir.join("boards.json");
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let p = path.clone();
                std::thread::spawn(move || {
                    for i in 0..25 {
                        save(&p, &vec![t; i + 1]).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let v: Vec<i32> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(!v.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
