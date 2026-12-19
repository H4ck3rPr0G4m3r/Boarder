//! The app's brain: boards, library, hotkeys, push-to-talk, and the engine handle.
//! Rust is the source of truth; the UI re-reads [`Core::snapshot`] whenever "changed" fires
//! (the webview is destroyed on close, so it must be able to start from nothing).

use crate::store::{self, Board, Boards, Library, PttMode, Settings, Sound, Source};
use anyhow::{Context, Result, anyhow, bail};
use boarder_engine::keys::{self, Hotkey, Hotkeys};
use boarder_engine::mixer::{PREVIEW_KEY, RATE};
use boarder_engine::{Clip, Engine, key_of, pcm};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug)]
enum Action {
    Sound(String),
    StopAll,
    Next,
    Prev,
    MicMute,
}

/// Decoded audio waiting in the trim editor (an import that is not saved yet).
pub struct Staged {
    pub id: String,
    pub pcm: std::sync::Arc<Vec<f32>>,
    pub name: String,
    pub source: Source,
}

pub struct Core {
    pub handle: AppHandle,
    pub dir: PathBuf,
    pub sounds_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub library: Mutex<Library>,
    pub boards: Mutex<Boards>,
    pub engine: Engine,
    pub http: reqwest::Client,
    hotkeys: OnceLock<Hotkeys>,
    /// Decoded clips of the live board (plus anything played since), by sound id.
    clips: Mutex<HashMap<String, Clip>>,
    /// Engine voice key to sound id, for the "now playing" display.
    keynames: Mutex<HashMap<u64, String>>,
    actions: Mutex<HashMap<i32, Action>>,
    /// Hotkeys another app already owns.
    pub conflicts: Mutex<Vec<String>>,
    pub staging: Mutex<VecDeque<Staged>>,
    /// Recently previewed market sounds (url, decoded audio).
    pub market_cache: Mutex<VecDeque<(String, std::sync::Arc<Vec<f32>>)>>,
    ptt_held: Mutex<Option<Hotkey>>,
    /// Queue mode: sounds waiting for the next push-to-talk press, oldest first.
    queue: Mutex<VecDeque<String>>,
    last_play: Mutex<Instant>,
    /// Bumped by stop_all so a delayed Press-mode play that lost the race is skipped.
    stop_gen: AtomicU64,
    window_open: AtomicBool,
}

impl Core {
    pub fn new(handle: AppHandle, dir: PathBuf) -> Result<Self> {
        let sounds_dir = dir.join("sounds");
        std::fs::create_dir_all(&sounds_dir).context("create sounds folder")?;
        let settings: Settings = store::load(&dir.join("settings.json"));
        let library: Library = store::load(&dir.join("library.json"));
        let mut boards: Boards = store::load(&dir.join("boards.json"));
        boards.repair();

        let h = handle.clone();
        let engine = Engine::start(settings.routing.clone(), move |status| {
            let _ = h.emit("status", status);
            crate::tray::refresh(&h);
        });
        engine.set_volumes(settings.mic_volume, settings.call_volume, settings.monitor_volume);
        engine.set_mic_gate(gate_key(&settings).is_some());

        Ok(Self {
            handle,
            sounds_dir,
            settings: Mutex::new(settings),
            library: Mutex::new(library),
            boards: Mutex::new(boards),
            engine,
            http: crate::market::client(),
            hotkeys: OnceLock::new(),
            clips: Mutex::new(HashMap::new()),
            keynames: Mutex::new(HashMap::new()),
            actions: Mutex::new(HashMap::new()),
            conflicts: Mutex::new(Vec::new()),
            staging: Mutex::new(VecDeque::new()),
            market_cache: Mutex::new(VecDeque::new()),
            ptt_held: Mutex::new(None),
            queue: Mutex::new(VecDeque::new()),
            last_play: Mutex::new(Instant::now()),
            stop_gen: AtomicU64::new(0),
            window_open: AtomicBool::new(false),
            dir,
        })
    }

    /// Starts the hotkey thread, the push-to-talk watcher and the level meter feed.
    pub fn start_background(&'static self) {
        let hk = Hotkeys::start(
            move |id| self.on_hotkey(id),
            move |failed| {
                let actions = self.actions.lock();
                let combos: Vec<String> = failed
                    .iter()
                    .filter_map(|id| actions.get(id).map(|_| *id))
                    .filter_map(|id| self.combo_for_id(id))
                    .collect();
                drop(actions);
                *self.conflicts.lock() = combos;
                self.changed();
            },
        );
        let _ = self.hotkeys.set(hk);
        let live = self.boards.lock().live.clone();
        self.activate(&live, false);

        std::thread::Builder::new()
            .name("ptt+levels".into())
            .spawn(move || {
                let mut tick = 0u32;
                let mut queue_was_down = false;
                loop {
                    // 10 ms: the push-to-talk gate follows the held key with little delay.
                    std::thread::sleep(Duration::from_millis(10));
                    tick = tick.wrapping_add(1);
                    let (gate, queue) = {
                        let s = self.settings.lock();
                        (gate_key(&s), queue_key(&s))
                    };
                    if let Some(hk) = gate {
                        self.engine.set_mic_open(keys::is_down(hk));
                    }
                    // Queue mode: each new press of the push-to-talk key plays the next sound.
                    let down = queue.is_some_and(keys::is_down);
                    if down && !queue_was_down {
                        self.play_queued();
                    }
                    queue_was_down = down;
                    if tick % 4 != 0 {
                        continue;
                    }
                    self.ptt_release_if_idle();
                    if self.window_open.load(Relaxed) {
                        let lv = self.engine.levels();
                        let names = self.keynames.lock();
                        let playing: Vec<Value> = lv
                            .playing
                            .iter()
                            .filter_map(|(k, p)| {
                                let id = if *k == PREVIEW_KEY { Some("preview".to_string()) } else { names.get(k).cloned() };
                                id.map(|id| json!({ "id": id, "p": p }))
                            })
                            .collect();
                        drop(names);
                        let _ = self.handle.emit_to(
                            "main",
                            "levels",
                            json!({ "mic": lv.mic, "call": lv.call, "monitor": lv.monitor, "playing": playing }),
                        );
                    } else if tick % 100 == 0 {
                        let _ = self.engine.levels(); // keep peak meters from holding stale values
                    }
                }
            })
            .expect("spawn ptt thread");
    }

    pub fn set_window_open(&self, open: bool) {
        self.window_open.store(open, Relaxed);
    }

    // -----------------------------------------------------------------------------------
    // Persistence and notifications

    pub fn save_settings(&self) -> Result<()> {
        store::save(&self.dir.join("settings.json"), &*self.settings.lock())
    }
    pub fn save_library(&self) -> Result<()> {
        store::save(&self.dir.join("library.json"), &*self.library.lock())
    }
    pub fn save_boards(&self) -> Result<()> {
        store::save(&self.dir.join("boards.json"), &*self.boards.lock())
    }

    /// Tells the UI and tray that something changed.
    pub fn changed(&self) {
        let _ = self.handle.emit("changed", ());
        crate::tray::refresh(&self.handle);
    }

    pub fn toast(&self, kind: &str, text: impl Into<String>) {
        let _ = self.handle.emit("toast", json!({ "kind": kind, "text": text.into() }));
    }

    pub fn snapshot(&self) -> Value {
        let settings = self.settings.lock().clone();
        let boards = self.boards.lock().clone();
        json!({
            "settings": settings,
            "sounds": self.library.lock().sounds,
            "boards": boards.boards,
            "live": boards.live,
            "status": self.engine.status(),
            "conflicts": *self.conflicts.lock(),
            "micMuted": self.engine.mic_muted(),
            "queued": *self.queue.lock(),
            "builtinFreesound": crate::market::BUILTIN_FREESOUND_KEY.is_some(),
            "version": self.handle.package_info().version.to_string(),
        })
    }

    // -----------------------------------------------------------------------------------
    // Sounds

    pub fn sound(&self, id: &str) -> Option<Sound> {
        self.library.lock().sounds.iter().find(|s| s.id == id).cloned()
    }

    pub fn sound_path(&self, s: &Sound) -> PathBuf {
        self.sounds_dir.join(&s.file)
    }

    fn load_clip(&self, s: &Sound) -> Result<Clip> {
        let start = (s.start * RATE as f64).round() as usize;
        let end = (s.end * RATE as f64).round() as usize;
        Clip::load(&self.sound_path(s), start, end)
    }

    fn clip(&self, s: &Sound) -> Result<Clip> {
        if let Some(c) = self.clips.lock().get(&s.id) {
            return Ok(c.clone());
        }
        let c = self.load_clip(s)?;
        self.clips.lock().insert(s.id.clone(), c.clone());
        Ok(c)
    }

    /// Plays a sound, or in queue mode holds it until the next push-to-talk press.
    pub fn play(&'static self, id: &str) -> Result<()> {
        let s = self.sound(id).ok_or_else(|| anyhow!("sound not found"))?;
        let queue = queue_key(&self.settings.lock());
        match queue {
            // Already talking: the voice app is sending, so play right away.
            Some(hk) if !keys::is_down(hk) => self.enqueue(&s),
            _ => self.play_now(&s, false),
        }
    }

    /// `delay`: the push-to-talk key was just pressed, so the voice app is still opening the mic.
    fn play_now(&'static self, s: &Sound, delay: bool) -> Result<()> {
        let clip = self.clip(s)?;
        let key = key_of(&s.id);
        self.keynames.lock().insert(key, s.id.clone());
        let gain = s.gain();
        if self.ptt_press() || delay {
            // Push-to-talk was just pressed: give the voice app a moment to open the
            // mic, or the start of short sounds is cut off.
            let gen_at_press = self.stop_gen.load(Relaxed);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                if self.stop_gen.load(Relaxed) == gen_at_press {
                    self.engine.play(key, &clip, gain);
                }
            });
        } else {
            self.engine.play(key, &clip, gain);
        }
        Ok(())
    }

    pub fn stop(&self, id: &str) {
        self.engine.stop(key_of(id));
    }

    /// Stops every sound and empties the push-to-talk queue.
    pub fn stop_all(&self) {
        self.stop_gen.fetch_add(1, Relaxed);
        self.engine.stop_all();
        self.clear_queue();
    }

    // -----------------------------------------------------------------------------------
    // Push-to-talk queue

    /// Pressing a queued sound again takes it back out.
    fn enqueue(&self, s: &Sound) -> Result<()> {
        self.clip(s)?; // decode now, so the push-to-talk press plays it at once
        let key = self.settings.lock().ptt_key.clone().unwrap_or_default();
        let msg = {
            let mut q = self.queue.lock();
            if let Some(i) = q.iter().position(|x| *x == s.id) {
                q.remove(i);
                format!("{} taken out of the queue", s.name)
            } else if q.len() >= QUEUE_MAX {
                format!("The queue is full ({QUEUE_MAX} sounds). Press {key} to play one.")
            } else {
                q.push_back(s.id.clone());
                match q.len() {
                    1 => format!("{} plays when you press {key}", s.name),
                    n => format!("{} queued ({n} waiting)", s.name),
                }
            }
        };
        self.toast("queue", msg);
        self.changed();
        Ok(())
    }

    fn play_queued(&'static self) {
        let Some(id) = self.queue.lock().pop_front() else { return };
        if let Some(s) = self.sound(&id)
            && let Err(e) = self.play_now(&s, true)
        {
            tracing::warn!("play queued: {e:#}");
        }
        self.changed();
    }

    fn clear_queue(&self) {
        let had = {
            let mut q = self.queue.lock();
            let had = !q.is_empty();
            q.clear();
            had
        };
        if had {
            self.changed();
        }
    }

    /// Previews a stored sound (optionally another trim) on the monitor only.
    pub fn preview_sound(&self, id: &str, range: Option<(f64, f64)>, volume: Option<f32>, normalize: Option<bool>) -> Result<()> {
        let s = self.sound(id).ok_or_else(|| anyhow!("sound not found"))?;
        let (a, b) = range.unwrap_or((s.start, s.end));
        let clip = Clip::load(&self.sound_path(&s), (a * RATE as f64) as usize, (b * RATE as f64) as usize)?;
        let norm = if normalize.unwrap_or(s.normalize) {
            if range.is_some() {
                let pcm = pcm::read_wav_f32(&self.sound_path(&s))?;
                pcm::db_to_gain(pcm::normalize_gain_db(slice_secs(&pcm, a, b)))
            } else {
                pcm::db_to_gain(s.norm_db)
            }
        } else {
            1.0
        };
        self.engine.preview(&clip, volume.unwrap_or(s.volume) * norm);
        Ok(())
    }

    /// Saves decoded audio as a new library sound; optionally adds it to a board and a key.
    pub fn add_sound(
        &self,
        pcm: &[f32],
        name: &str,
        source: Source,
        range: Option<(f64, f64)>,
        volume: f32,
        normalize: bool,
        board: Option<&str>,
        key: Option<String>,
    ) -> Result<Sound> {
        let id = store::new_id();
        let file = format!("{id}.wav");
        pcm::write_wav(&self.sounds_dir.join(&file), pcm)?;
        let duration = pcm.len() as f64 / 2.0 / RATE as f64;
        let (start, end) = range.map(|(a, b)| (a.clamp(0.0, duration), b.clamp(0.0, duration))).unwrap_or((0.0, duration));
        let (start, end) = if end - start < 0.02 { (0.0, duration) } else { (start, end) };
        let sound = Sound {
            id: id.clone(),
            name: store::clean_name(name),
            file,
            duration,
            start,
            end,
            volume: volume.clamp(0.0, 2.0),
            normalize,
            norm_db: pcm::normalize_gain_db(slice_secs(pcm, start, end)),
            source,
            added: store::now_secs(),
        };
        self.library.lock().sounds.push(sound.clone());
        self.save_library()?;
        if let Some(b) = board {
            self.board_add_pads(b, &[id.clone()])?;
            if let Some(k) = key {
                self.bind(b, &k, Some(&id))?;
            }
        }
        self.changed();
        Ok(sound)
    }

    pub fn update_sound(&self, patch: &Value) -> Result<Sound> {
        let id = patch["id"].as_str().ok_or_else(|| anyhow!("missing id"))?.to_string();
        let mut s = self.sound(&id).ok_or_else(|| anyhow!("sound not found"))?;
        let old_range = (s.start, s.end);
        if let Some(n) = patch["name"].as_str() {
            s.name = store::clean_name(n);
        }
        if let Some(v) = patch["volume"].as_f64() {
            s.volume = (v as f32).clamp(0.0, 2.0);
        }
        if let Some(v) = patch["normalize"].as_bool() {
            s.normalize = v;
        }
        if let (Some(a), Some(b)) = (patch["start"].as_f64(), patch["end"].as_f64()) {
            let (a, b) = (a.clamp(0.0, s.duration), b.clamp(0.0, s.duration));
            if b - a >= 0.02 {
                s.start = a;
                s.end = b;
            }
        }
        if (s.start, s.end) != old_range {
            let pcm = pcm::read_wav_f32(&self.sound_path(&s))?;
            s.norm_db = pcm::normalize_gain_db(slice_secs(&pcm, s.start, s.end));
            self.clips.lock().remove(&s.id);
        }
        if let Some(slot) = self.library.lock().sounds.iter_mut().find(|x| x.id == id) {
            *slot = s.clone();
        }
        self.save_library()?;
        self.changed();
        Ok(s)
    }

    pub fn delete_sound(&self, id: &str) -> Result<()> {
        let Some(s) = self.sound(id) else { return Ok(()) };
        self.engine.stop(key_of(id));
        self.library.lock().sounds.retain(|x| x.id != id);
        let mut live_touched = false;
        {
            let mut boards = self.boards.lock();
            let live = boards.live.clone();
            for b in &mut boards.boards {
                let before = b.keys.len();
                b.pads.retain(|p| p != id);
                b.keys.retain(|_, v| v != id);
                live_touched |= b.id == live && b.keys.len() != before;
            }
        }
        self.clips.lock().remove(id);
        self.queue.lock().retain(|x| x != id);
        let _ = std::fs::remove_file(self.sound_path(&s));
        self.save_library()?;
        self.save_boards()?;
        if live_touched {
            self.register_hotkeys();
        }
        self.changed();
        Ok(())
    }

    pub fn sound_peaks(&self, id: &str, buckets: usize) -> Result<Vec<u8>> {
        let s = self.sound(id).ok_or_else(|| anyhow!("sound not found"))?;
        let pcm = pcm::read_wav_f32(&self.sound_path(&s))?;
        Ok(pcm::peaks(&pcm, buckets))
    }

    // -----------------------------------------------------------------------------------
    // Boards

    pub fn board_create(&self, name: &str) -> Result<String> {
        let b = Board { id: store::new_id(), name: store::clean_name(name), ..Default::default() };
        let id = b.id.clone();
        self.boards.lock().boards.push(b);
        self.save_boards()?;
        self.changed();
        Ok(id)
    }

    pub fn board_update(&self, id: &str, f: impl FnOnce(&mut Board)) -> Result<()> {
        let live = {
            let mut boards = self.boards.lock();
            let b = boards.get_mut(id).ok_or_else(|| anyhow!("board not found"))?;
            f(b);
            boards.live == id
        };
        self.save_boards()?;
        if live {
            self.register_hotkeys();
        }
        self.changed();
        Ok(())
    }

    pub fn board_delete(&self, id: &str) -> Result<()> {
        let was_live = {
            let mut boards = self.boards.lock();
            if boards.boards.len() <= 1 {
                bail!("the last board can't be deleted");
            }
            boards.boards.retain(|b| b.id != id);
            let was_live = boards.live == id;
            boards.repair();
            was_live
        };
        self.save_boards()?;
        if was_live {
            let live = self.boards.lock().live.clone();
            self.activate(&live, false);
        }
        self.changed();
        Ok(())
    }

    pub fn board_add_pads(&self, board: &str, ids: &[String]) -> Result<()> {
        self.board_update(board, |b| {
            for id in ids {
                if !b.pads.contains(id) {
                    b.pads.push(id.clone());
                }
            }
        })
    }

    /// Binds `combo` to a sound on a board (None unbinds). A sound has at most one key per
    /// board, so binding moves it.
    pub fn bind(&self, board: &str, combo: &str, sound: Option<&str>) -> Result<()> {
        let hk = Hotkey::parse(combo).ok_or_else(|| anyhow!("{combo} can't be used as a hotkey"))?;
        if hk.is_mouse() {
            bail!("mouse buttons can't trigger sounds");
        }
        let globals = self.settings.lock().keys.clone();
        let taken = [&globals.stop_all, &globals.next_board, &globals.prev_board, &globals.mic_mute]
            .into_iter()
            .flatten()
            .filter_map(|k| Hotkey::parse(k))
            .any(|g| g == hk);
        if taken && sound.is_some() {
            bail!("{combo} is already a global key (Settings)");
        }
        if sound.is_some() && ptt_collides(&self.settings.lock(), combo) {
            bail!("{combo} is the push-to-talk key");
        }
        let canonical = canonical_combo(combo);
        self.board_update(board, |b| {
            b.keys.retain(|k, _| canonical_combo(k) != canonical);
            if let Some(id) = sound {
                b.keys.retain(|_, v| v != id);
                b.keys.insert(canonical.clone(), id.to_string());
                if !b.pads.iter().any(|p| p == id) {
                    b.pads.push(id.to_string());
                }
            }
        })
    }

    /// Makes a board live: loads its sounds and registers its keys.
    pub fn activate(&self, id: &str, cue: bool) {
        let board = {
            let mut boards = self.boards.lock();
            if boards.get(id).is_none() {
                return;
            }
            boards.live = id.to_string();
            boards.live().clone()
        };
        let _ = self.save_boards();
        // Keep clips this board also uses, load the rest, drop the others.
        let wanted: HashSet<String> = board.pads.iter().chain(board.keys.values()).cloned().collect();
        self.clips.lock().retain(|k, _| wanted.contains(k));
        let sounds: Vec<Sound> = self.library.lock().sounds.iter().filter(|s| wanted.contains(&s.id)).cloned().collect();
        for s in sounds {
            if self.clips.lock().contains_key(&s.id) {
                continue;
            }
            match self.load_clip(&s) {
                Ok(c) => {
                    self.clips.lock().insert(s.id.clone(), c);
                }
                Err(e) => tracing::warn!("load {}: {e:#}", s.name),
            }
        }
        self.register_hotkeys();
        if cue && self.settings.lock().board_cue {
            self.engine.cue();
        }
        self.changed();
    }

    fn step_board(&self, delta: isize) {
        let next = {
            let boards = self.boards.lock();
            let n = boards.boards.len() as isize;
            let i = boards.boards.iter().position(|b| b.id == boards.live).unwrap_or(0) as isize;
            boards.boards[((i + delta).rem_euclid(n)) as usize].clone()
        };
        self.activate(&next.id, true);
        self.toast("board", format!("{} is live", next.name));
    }

    /// Auto-switch: a linked game came to the foreground.
    pub fn on_foreground(&self, exe: &str) {
        let target = {
            let boards = self.boards.lock();
            boards
                .boards
                .iter()
                .find(|b| b.games.iter().any(|g| g == exe))
                .filter(|b| b.id != boards.live)
                .map(|b| (b.id.clone(), b.name.clone()))
        };
        if let Some((id, name)) = target {
            self.activate(&id, true);
            self.toast("board", format!("{name} is live (game detected)"));
        }
    }

    // -----------------------------------------------------------------------------------
    // Hotkeys

    fn combo_for_id(&self, id: i32) -> Option<String> {
        let g = self.settings.lock().keys.clone();
        match id {
            1 => g.stop_all,
            2 => g.next_board,
            3 => g.prev_board,
            4 => g.mic_mute,
            _ => {
                let boards = self.boards.lock();
                let board = boards.live();
                board.keys.keys().nth((id - 100) as usize).cloned()
            }
        }
    }

    pub fn register_hotkeys(&self) {
        let Some(hk) = self.hotkeys.get() else { return };
        let g = self.settings.lock().keys.clone();
        let mut binds = Vec::new();
        let mut actions = HashMap::new();
        for (id, combo, action) in [
            (1, g.stop_all, Action::StopAll),
            (2, g.next_board, Action::Next),
            (3, g.prev_board, Action::Prev),
            (4, g.mic_mute, Action::MicMute),
        ] {
            if let Some(k) = combo.as_deref().and_then(Hotkey::parse) {
                binds.push((id, k));
                actions.insert(id, action);
            }
        }
        let board = self.boards.lock().live().clone();
        for (i, (combo, sound)) in board.keys.iter().enumerate() {
            if let Some(k) = Hotkey::parse(combo) {
                let id = 100 + i as i32;
                binds.push((id, k));
                actions.insert(id, Action::Sound(sound.clone()));
            }
        }
        *self.actions.lock() = actions;
        hk.set(binds);
    }

    fn on_hotkey(&'static self, id: i32) {
        let action = self.actions.lock().get(&id).cloned();
        match action {
            Some(Action::Sound(s)) => {
                if let Err(e) = self.play(&s) {
                    tracing::warn!("play: {e:#}");
                }
            }
            Some(Action::StopAll) => self.stop_all(),
            Some(Action::Next) => self.step_board(1),
            Some(Action::Prev) => self.step_board(-1),
            Some(Action::MicMute) => {
                let m = !self.engine.mic_muted();
                self.engine.set_mic_muted(m);
                self.toast("mic", if m { "Mic muted" } else { "Mic live" });
                self.changed();
            }
            None => {}
        }
    }

    // -----------------------------------------------------------------------------------
    // Push-to-talk helper

    /// Presses the push-to-talk key (Press mode). Returns true if it was just pressed.
    fn ptt_press(&self) -> bool {
        *self.last_play.lock() = Instant::now();
        let (on, key) = {
            let s = self.settings.lock();
            (s.ptt_enabled && s.ptt_mode == PttMode::Press, s.ptt_key.clone())
        };
        let Some(hk) = key.filter(|_| on).as_deref().and_then(Hotkey::parse) else { return false };
        let mut held = self.ptt_held.lock();
        if held.is_none() {
            keys::send(hk, true);
            *held = Some(hk);
            return true;
        }
        false
    }

    fn ptt_release_if_idle(&self) {
        let mut held = self.ptt_held.lock();
        let Some(hk) = *held else { return };
        if !self.engine.sounds_playing() && self.last_play.lock().elapsed() > Duration::from_millis(350) {
            keys::send(hk, false);
            *held = None;
        }
    }

    pub fn release_ptt(&self) {
        if let Some(hk) = self.ptt_held.lock().take() {
            keys::send(hk, false);
        }
    }

    // -----------------------------------------------------------------------------------
    // Settings

    pub fn apply_settings(&self, new: Settings) -> Result<()> {
        let old = self.settings.lock().clone();
        for k in [&new.keys.stop_all, &new.keys.next_board, &new.keys.prev_board, &new.keys.mic_mute].into_iter().flatten() {
            if Hotkey::parse(k).is_none() {
                bail!("{k} can't be used as a hotkey");
            }
        }
        if let Some(k) = new.ptt_key.as_deref() {
            if Hotkey::parse(k).is_none() {
                bail!("{k} can't be used as the push-to-talk key");
            }
        }
        let ptt_touched = new.ptt_key != old.ptt_key
            || !old.ptt_enabled
            || serde_json::to_value(&new.keys).ok() != serde_json::to_value(&old.keys).ok();
        if let (true, true) = (new.ptt_enabled, ptt_touched) {
            if let Some(k) = new.ptt_key.as_deref() {
                let globals = [&new.keys.stop_all, &new.keys.next_board, &new.keys.prev_board, &new.keys.mic_mute];
                if globals.into_iter().flatten().any(|g| same_key(g, k)) {
                    bail!("{k} is already a global key; pick another push-to-talk key");
                }
                if self.boards.lock().boards.iter().any(|b| b.keys.keys().any(|bk| same_key(bk, k))) {
                    bail!("{k} is bound to a sound; pick another push-to-talk key");
                }
            }
        }
        *self.settings.lock() = new.clone();
        self.save_settings()?;
        if new.routing != old.routing {
            self.engine.set_routing(new.routing.clone());
        }
        self.engine.set_volumes(new.mic_volume, new.call_volume, new.monitor_volume);
        if !new.ptt_enabled || new.ptt_key != old.ptt_key || new.ptt_mode != old.ptt_mode {
            self.release_ptt();
        }
        self.engine.set_mic_gate(gate_key(&new).is_some());
        if queue_key(&new) != queue_key(&old) {
            self.queue.lock().clear();
        }
        if serde_json::to_value(&new.keys).ok() != serde_json::to_value(&old.keys).ok() {
            self.register_hotkeys();
        }
        if new.start_with_windows != old.start_with_windows {
            crate::apply_autostart(&self.handle, new.start_with_windows);
        }
        self.changed();
        Ok(())
    }

    pub fn freesound_key(&self) -> Option<String> {
        self.settings
            .lock()
            .freesound_key
            .clone()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| crate::market::BUILTIN_FREESOUND_KEY.map(str::to_string))
    }
}

fn same_key(a: &str, b: &str) -> bool {
    match (Hotkey::parse(a), Hotkey::parse(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// True when `combo` is the active push-to-talk key (which must stay free for the voice app).
fn ptt_collides(s: &Settings, combo: &str) -> bool {
    s.ptt_enabled && s.ptt_key.as_deref().is_some_and(|k| same_key(k, combo))
}

/// The key that opens the mic, when Boarder does push-to-talk itself (Gate mode).
fn gate_key(s: &Settings) -> Option<Hotkey> {
    (s.ptt_enabled && s.ptt_mode == PttMode::Gate).then_some(())?;
    s.ptt_key.as_deref().and_then(Hotkey::parse)
}

/// The key that plays queued sounds (Queue mode).
fn queue_key(s: &Settings) -> Option<Hotkey> {
    (s.ptt_enabled && s.ptt_mode == PttMode::Queue).then_some(())?;
    s.ptt_key.as_deref().and_then(Hotkey::parse)
}

/// The most sounds that can wait for push-to-talk at once.
const QUEUE_MAX: usize = 8;

/// "alt+2" and "Alt+2" are the same key.
pub fn canonical_combo(combo: &str) -> String {
    let mut mods = Vec::new();
    let mut key = String::new();
    for p in combo.split('+').map(str::trim) {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods.push((0, "Ctrl")),
            "alt" => mods.push((1, "Alt")),
            "shift" => mods.push((2, "Shift")),
            "win" => mods.push((3, "Win")),
            _ => {
                key = if p.len() == 1 { p.to_ascii_uppercase() } else { p.to_string() };
            }
        }
    }
    mods.sort();
    mods.dedup();
    mods.iter().map(|(_, m)| m.to_string()).chain([key]).collect::<Vec<_>>().join("+")
}

pub fn slice_secs(stereo: &[f32], a: f64, b: f64) -> &[f32] {
    let frames = stereo.len() / 2;
    let i = ((a * RATE as f64) as usize).min(frames);
    let j = ((b * RATE as f64) as usize).clamp(i, frames);
    &stereo[i * 2..j * 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ptt_collision() {
        let mut s = Settings { ptt_key: Some("F9".into()), ..Default::default() };
        assert!(!ptt_collides(&s, "F9"), "disabled PTT reserves nothing");
        s.ptt_enabled = true;
        assert!(ptt_collides(&s, "f9"));
        assert!(!ptt_collides(&s, "Ctrl+F9"));
        assert!(!ptt_collides(&s, "F8"));
        assert!(same_key("Alt+2", "alt+2"));
    }

    #[test]
    fn canonical() {
        assert_eq!(canonical_combo("alt+2"), "Alt+2");
        assert_eq!(canonical_combo("Shift+Ctrl+f"), "Ctrl+Shift+F");
        assert_eq!(canonical_combo("Num7"), "Num7");
    }
}
