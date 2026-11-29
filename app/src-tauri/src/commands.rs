//! Everything the UI can ask for.

use crate::CoreRef;
use crate::core::{Staged, slice_secs};
use crate::market::{self, Item};
use crate::store::{Settings, Sound, Source};
use boarder_engine::mixer::RATE;
use boarder_engine::{Clip, decode, pcm};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn errs(e: anyhow::Error) -> String {
    format!("{e:#}")
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?.map_err(errs)
}

#[tauri::command]
pub fn get_state(core: State<CoreRef>) -> Value {
    core.0.snapshot()
}

#[tauri::command]
pub async fn list_devices() -> Res<boarder_engine::devices::DeviceList> {
    blocking(|| Ok(boarder_engine::devices::list_devices())).await
}

#[tauri::command]
pub fn save_settings(core: State<CoreRef>, settings: Settings) -> Res<()> {
    core.0.apply_settings(settings).map_err(errs)
}

#[tauri::command]
pub fn set_mic_muted(core: State<CoreRef>, muted: bool) {
    core.0.engine.set_mic_muted(muted);
    core.0.changed();
}

// ---------------------------------------------------------------------------------------
// Playback

#[tauri::command]
pub fn play(core: State<CoreRef>, id: String) -> Res<()> {
    core.0.play(&id).map_err(errs)
}

#[tauri::command]
pub fn stop(core: State<CoreRef>, id: String) {
    core.0.stop(&id);
}

#[tauri::command]
pub fn stop_all(core: State<CoreRef>) {
    core.0.engine.stop_all();
}

/// The board-switch blip, on the headphones (setup: "does my monitor work?").
#[tauri::command]
pub fn test_cue(core: State<CoreRef>) {
    core.0.engine.cue();
}

#[tauri::command]
pub fn stop_preview(core: State<CoreRef>) {
    core.0.engine.stop_preview();
}

#[tauri::command]
pub async fn preview_sound(
    core: State<'_, CoreRef>,
    id: String,
    start: Option<f64>,
    end: Option<f64>,
    volume: Option<f32>,
    normalize: Option<bool>,
) -> Res<()> {
    let c = core.0;
    let range = start.zip(end);
    blocking(move || c.preview_sound(&id, range, volume, normalize)).await
}

// ---------------------------------------------------------------------------------------
// Boards

#[tauri::command]
pub fn board_create(core: State<CoreRef>, name: String) -> Res<String> {
    core.0.board_create(&name).map_err(errs)
}

#[tauri::command]
pub fn board_rename(core: State<CoreRef>, id: String, name: String) -> Res<()> {
    core.0.board_update(&id, |b| b.name = crate::store::clean_name(&name)).map_err(errs)
}

#[tauri::command]
pub fn board_delete(core: State<CoreRef>, id: String) -> Res<()> {
    core.0.board_delete(&id).map_err(errs)
}

#[tauri::command]
pub async fn board_activate(core: State<'_, CoreRef>, id: String) -> Res<()> {
    let c = core.0;
    blocking(move || {
        c.activate(&id, false);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn board_set_games(core: State<CoreRef>, id: String, games: Vec<String>) -> Res<()> {
    let games: Vec<String> = games.into_iter().map(|g| g.trim().to_lowercase()).filter(|g| !g.is_empty()).collect();
    core.0.board_update(&id, |b| b.games = games).map_err(errs)
}

#[tauri::command]
pub fn board_set_pads(core: State<CoreRef>, id: String, pads: Vec<String>) -> Res<()> {
    core.0.board_update(&id, |b| b.pads = pads).map_err(errs)
}

#[tauri::command]
pub async fn board_add_pads(core: State<'_, CoreRef>, id: String, sounds: Vec<String>) -> Res<()> {
    let c = core.0;
    blocking(move || c.board_add_pads(&id, &sounds)).await
}

#[tauri::command]
pub fn board_remove_pad(core: State<CoreRef>, id: String, sound: String) -> Res<()> {
    core.0
        .board_update(&id, |b| {
            b.pads.retain(|p| *p != sound);
            b.keys.retain(|_, v| *v != sound);
        })
        .map_err(errs)
}

#[tauri::command]
pub fn board_bind(core: State<CoreRef>, id: String, combo: String, sound: Option<String>) -> Res<()> {
    core.0.bind(&id, &combo, sound.as_deref()).map_err(errs)
}

// ---------------------------------------------------------------------------------------
// Sounds

#[tauri::command]
pub async fn sound_update(core: State<'_, CoreRef>, patch: Value) -> Res<Sound> {
    let c = core.0;
    blocking(move || c.update_sound(&patch)).await
}

#[tauri::command]
pub fn sound_delete(core: State<CoreRef>, id: String) -> Res<()> {
    core.0.delete_sound(&id).map_err(errs)
}

#[tauri::command]
pub async fn sound_peaks(core: State<'_, CoreRef>, id: String, buckets: usize) -> Res<Vec<u8>> {
    let c = core.0;
    blocking(move || c.sound_peaks(&id, buckets.clamp(16, 4096))).await
}

// ---------------------------------------------------------------------------------------
// Import

#[tauri::command]
pub async fn import_probe(path: PathBuf) -> Res<Vec<decode::TrackInfo>> {
    blocking(move || decode::probe(&path)).await
}

#[tauri::command]
pub async fn import_load(core: State<'_, CoreRef>, path: PathBuf, track: Option<u32>, track_name: Option<String>, multi: Option<bool>) -> Res<Value> {
    let c = core.0;
    blocking(move || {
        let pcm = decode::decode_file(&path, track)?;
        anyhow::ensure!(pcm.len() >= 2 * (RATE as usize / 50), "this audio is shorter than 20 ms");
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let multi = multi.unwrap_or(false);
        let name = match (&track_name, multi) {
            (Some(t), true) => format!("{stem} ({t})"),
            _ => stem,
        };
        let duration = pcm.len() as f64 / 2.0 / RATE as f64;
        let peaks = pcm::peaks(&pcm, 1600);
        let id = crate::store::new_id();
        let mut staging = c.staging.lock();
        staging.push_back(Staged {
            id: id.clone(),
            pcm: Arc::new(pcm),
            name: name.clone(),
            source: Source { kind: if multi { "clip".into() } else { "file".into() }, ..Default::default() },
        });
        while staging.len() > 3 {
            staging.pop_front();
        }
        Ok(json!({ "id": id, "name": name, "duration": duration, "peaks": peaks }))
    })
    .await
}

fn staged_pcm(core: &crate::core::Core, id: &str) -> anyhow::Result<(Arc<Vec<f32>>, String, Source)> {
    core.staging
        .lock()
        .iter()
        .find(|s| s.id == id)
        .map(|s| (s.pcm.clone(), s.name.clone(), s.source.clone()))
        .ok_or_else(|| anyhow::anyhow!("this import expired; drop the file again"))
}

#[tauri::command]
pub async fn import_preview(core: State<'_, CoreRef>, id: String, start: f64, end: f64, volume: f32, normalize: bool) -> Res<()> {
    let c = core.0;
    blocking(move || {
        let (pcm, _, _) = staged_pcm(c, &id)?;
        let part = slice_secs(&pcm, start, end);
        let g = if normalize { pcm::db_to_gain(pcm::normalize_gain_db(part)) } else { 1.0 };
        c.engine.preview(&Clip::from_f32(part), volume * g);
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub struct Commit {
    id: String,
    name: String,
    start: f64,
    end: f64,
    volume: f32,
    normalize: bool,
    board: Option<String>,
    key: Option<String>,
}

#[tauri::command]
pub async fn import_commit(core: State<'_, CoreRef>, req: Commit) -> Res<Sound> {
    let c = core.0;
    blocking(move || {
        let (pcm, _, source) = staged_pcm(c, &req.id)?;
        let s = c.add_sound(
            &pcm,
            &req.name,
            source,
            Some((req.start, req.end)),
            req.volume,
            req.normalize,
            req.board.as_deref(),
            req.key,
        )?;
        c.staging.lock().retain(|x| x.id != req.id);
        Ok(s)
    })
    .await
}

// ---------------------------------------------------------------------------------------
// Market

#[tauri::command]
pub async fn market_search(core: State<'_, CoreRef>, query: String, page: Option<u32>) -> Res<market::Results> {
    let c = core.0;
    Ok(market::search(&c.http, &query, page.unwrap_or(1), c.freesound_key()).await)
}

async fn fetch_decoded(c: &'static crate::core::Core, url: &str) -> Res<Arc<Vec<f32>>> {
    if let Some((_, p)) = c.market_cache.lock().iter().find(|(u, _)| u == url) {
        return Ok(p.clone());
    }
    let bytes = market::download(&c.http, url).await?;
    let ext = market::extension_of(url);
    let pcm = blocking(move || decode::decode_bytes(bytes, ext.as_deref())).await?;
    let pcm = Arc::new(pcm);
    let mut cache = c.market_cache.lock();
    cache.push_back((url.to_string(), pcm.clone()));
    while cache.len() > 24 {
        cache.pop_front();
    }
    Ok(pcm)
}

#[tauri::command]
pub async fn market_preview(core: State<'_, CoreRef>, item: Item) -> Res<f64> {
    let c = core.0;
    let pcm = fetch_decoded(c, &item.audio_url).await?;
    let g = pcm::db_to_gain(pcm::normalize_gain_db(&pcm));
    c.engine.preview(&Clip::from_f32(&pcm), g);
    Ok(pcm.len() as f64 / 2.0 / RATE as f64)
}

#[tauri::command]
pub async fn market_add(core: State<'_, CoreRef>, item: Item, board: Option<String>) -> Res<Sound> {
    let c = core.0;
    let url = item.page_url.clone().unwrap_or_else(|| item.audio_url.clone());
    // Already in the library: just put it on the board.
    let existing = c.library.lock().sounds.iter().find(|s| s.source.url.as_deref() == Some(url.as_str())).cloned();
    if let Some(s) = existing {
        if let Some(b) = board {
            c.board_add_pads(&b, &[s.id.clone()]).map_err(errs)?;
        }
        return Ok(s);
    }
    let pcm = fetch_decoded(c, &item.audio_url).await?;
    blocking(move || {
        c.add_sound(
            &pcm,
            &item.title,
            Source { kind: item.source.clone(), url: Some(url), author: item.author.clone(), license: item.license.clone() },
            None,
            1.0,
            true,
            board.as_deref(),
            None,
        )
    })
    .await
}

// ---------------------------------------------------------------------------------------
// Misc

/// Waits for a mouse side button press (the settings page can't see those reliably).
/// Ends early when the page stops listening (a keyboard key was chosen).
#[tauri::command]
pub async fn capture_side_button() -> Res<Option<String>> {
    CAPTURE_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    blocking(|| {
        Ok(boarder_engine::keys::capture_side_button(std::time::Duration::from_secs(10), || {
            CAPTURE_CANCEL.load(std::sync::atomic::Ordering::Relaxed)
        })
        .map(str::to_string))
    })
    .await
}

static CAPTURE_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub fn cancel_capture() {
    CAPTURE_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[tauri::command]
pub async fn list_running_apps() -> Res<Vec<crate::games::RunningApp>> {
    blocking(|| Ok(crate::games::running_apps())).await
}

#[tauri::command]
pub fn open_url(app: tauri::AppHandle, url: String) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("not a web address".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(err)
}

#[tauri::command]
pub fn open_sounds_folder(app: tauri::AppHandle, core: State<CoreRef>) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_path(core.0.sounds_dir.to_string_lossy(), None::<&str>).map_err(err)
}
