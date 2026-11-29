# Boarder: design

A free, light, standalone soundboard for Windows. Your mic and your sounds go into one
virtual cable, so friends in a Discord call or teammates in in-game voice hear both as
your voice.

## Why

Existing soundboards are paid, show ads, eat resources, and usually come bundled inside
some bigger app. Boarder is the opposite: free, local, one small app that disappears into
the tray while you play.

The other half of the problem is **getting sounds**. Boarder treats that as a core feature:
a built-in market for downloading sounds from the internet, and an import path for clips
(including BettrFTHR's MP4 clips of friends saying something in a call).

**Success:** while gaming you press `Alt+2` and your friends hear *vine boom*, instantly,
with your mic still working. When you hear a new sound you want, it's on a key within a
minute.

## Goals

- Mic + sounds mixed into a virtual audio cable (VAC), which Discord or the game uses as
  the microphone. Sounds also play on your own headphones (monitor), with a separate volume.
- One global hotkey per sound. Several boards; exactly one board is live at a time.
- Automatic board switching when a game linked to a board comes to the foreground.
- Market: search MyInstants and Freesound from one search bar, preview, one click to add.
- Import: drag-and-drop MP3, WAV, OGG, FLAC and MP4 (pick an audio track), then trim.
- A polished UI with two views of a board: **Pads** (tiles) and **Keys** (your keyboard).
- Nearly invisible footprint while the window is closed.

## Non-goals (v1)

- A built-in "replay buffer" that clips the call (BettrFTHR + MP4 import covers it).
- A hosted market, accounts, uploads, or sharing with friends.
- Radial wheel overlay or quick-search popup triggers.
- Voice changer, effects, ducking, macOS/Linux.
- Shipping our own virtual audio driver (the user already has VAC).

## Anti-goals

- Anything paid, ads, telemetry, or sign-in.
- Heavy idle footprint. Boarder must not be noticeable in-game.
- **Breaking the mic.** If Boarder's audio stalls, the user is silent in the call. Device
  errors are surfaced (toast + tray icon state) and recovered automatically, never silent.
- A sound that is slow to start. Key press to audio leaving the mixer must feel instant.

## Constraints

- Windows 10 2004+ / Windows 11, x64. The user has VAC (Virtual Audio Cable) installed.
- Rust + Tauri 2. Same frontend stack as the user's other app, BettrFTHR
  (`C:\Pedro\RandomCode\BettrFTHR`): React 19, Vite, Tailwind 4, zustand, TypeScript,
  `@fontsource-variable/geist` + `geist-mono`, `@phosphor-icons/react`.
- Same shape as BettrFTHR where it applies: frameless window, dark-only, tray, single
  instance, per-user NSIS installer, start with Windows (installed builds only), settings in
  `%APPDATA%\<identifier>\`. Identifier: `dev.boarder.app`.

## Approaches considered

### Where sounds come from
| | Approach | Trade-off |
|---|---|---|
| **✔ A** | **Market = browse existing libraries (MyInstants + Freesound)** | Huge catalog on day one, nothing to host. MyInstants has no official API, so its scraper can break. |
| B | Own hosted community market | Social and controllable, but needs server, storage, accounts, moderation; starts empty. A second project. |
| C | A now, pluggable for B later | Chosen A without designing for B. Sources still sit behind one small trait, which costs nothing. |

Picked by the user: **A**, plus MP4 import so BettrFTHR clips become sounds.

### How sounds are triggered in-game
| | Approach | Trade-off |
|---|---|---|
| **✔ A** | **One global hotkey per sound** | Fastest; limited keys, mitigated by modifier layers and per-board bindings. |
| B | Radial wheel overlay | Many sounds on one key; needs an overlay window, no exclusive fullscreen. |
| C | Quick-search popup | Unlimited, but hands leave WASD. |

Picked by the user: **A**.

### Main view
Three directions were mocked up: A pad grid, B "the keyboard is the board", C a dense rack
list. Picked by the user: **A + B** as two views of the same board.

### Boards and hotkeys
One live board at a time (same key can mean different sounds per board) vs. all boards live
(boards are folders, keys unique globally). Picked by the user: **one live board**, with
auto-switch per game.

### Process architecture
| | Approach | Trade-off |
|---|---|---|
| **✔ 1** | **Single process; engine as a crate inside the Tauri app** | One exe, simplest, lightest. A Rust-side crash drops mic passthrough until restart. |
| 2 | Separate engine process supervised by the app (BettrFTHR's pattern) | Crash isolation, but two processes + IPC protocol for a workload that doesn't need it. |
| ✗ | Native Rust UI (egui/iced) | User asked for Tauri. |
| ✗ | Web Audio / Tauri audio plugins | Can't do low-latency mic passthrough to a chosen device. |

Picked by the user: **1**.

## Architecture

```
┌──────────────────────── Boarder.exe (Tauri 2) ─────────────────────────┐
│ UI (WebView2, React) ── created on open, destroyed on close-to-tray    │
│        ▲ commands / events (Tauri IPC)                                  │
│ app shell: tray · single-instance · settings · library · boards        │
│            market client (reqwest) · importer · game watcher           │
│        │                                                               │
│ crates/engine (no Tauri dependency)                                    │
│   mic (cpal, WASAPI) ─► mic gain ─┐                                    │
│                                   ├─► mix ─► VAC output device         │
│   voices (decoded PCM) ─► sounds vol ┤                                 │
│                                   └─► monitor vol ─► headphones device │
│   global hotkeys (RegisterHotKey, own thread)                          │
└────────────────────────────────────────────────────────────────────────┘
```

- **Workspace:** `crates/engine` (audio graph, devices, voices, decoding, hotkeys) and
  `app/src-tauri` (shell), mirroring BettrFTHR's layout. The engine is testable without Tauri.
- **Audio libraries:** `cpal` (WASAPI) for devices, `symphonia` for decoding (MP3, WAV, OGG
  Vorbis, FLAC, MP4/AAC), `rubato` for resampling.
- **Mix format:** 48 kHz, stereo, f32 internally. Each device stream is resampled to/from
  its native format as needed.
- **The mic goes to VAC only, not to the monitor** (you don't hear yourself). Sounds go to
  both VAC and monitor. *(My call.)*
- **Latency target:** mic to VAC ≤ 30 ms added; key press to sound in the mix ≤ 20 ms.
- **Sound memory:** the active board's sounds are decoded once into memory (i16 PCM at
  48 kHz) when the board becomes live, so presses start instantly. Sounds longer than 30 s
  stream from disk instead. Switching boards swaps the decoded set.
- **Footprint:** closing the window destroys the webview (not just hides it); reopening
  recreates it. Targets with the window closed: ~20 MB RAM plus the active board's decoded
  sounds (a 20-sound board of short clips is ≈10 MB), and under 1% CPU (mic passthrough only).
- **Clock drift:** mic, VAC and monitor are three independent device clocks. WASAPI shared
  mode only. Streams are joined by ring buffers with **drift compensation** (the resampler
  ratio is nudged to keep each buffer near its target fill), so the mic never glitches
  periodically and latency doesn't creep up over a long session. *(My call.)*
- **Long sounds:** sounds over 30 s keep their first ~3 s decoded in memory and stream the
  rest from a non-audio thread, so they start (and restart) as fast as short ones. *(My call.)*
- **Resilience:** device disconnects and format changes are detected and the stream is
  re-opened, retrying until the device returns. While a device is missing, the tray icon
  shows a warning state and the window shows what is wrong. Callback code is wrapped in
  `catch_unwind`; a panic outputs silence for that buffer and triggers a stream rebuild,
  never a process exit. *(My call; this is why the single-process design is acceptable.)*
- **Rust is the source of truth.** Because the webview is destroyed on close, the frontend
  re-fetches all state from Rust each time the window opens and then follows events.

## Behavior

### Playback
- Sounds are polyphonic: different sounds overlap freely.
- Pressing the key of a sound that is already playing **restarts** it. *(My call.)*
- Per-sound volume and non-destructive trim (start/end stored as metadata).
- **Loudness normalization on import:** each sound gets a gain so sounds from different
  sources land at a similar loudness; per-sound volume applies on top. *(My call; the user
  can turn it off per sound.)*
- Global keys, live on every board: **Stop all** (default `Pause`), **Next board** /
  **Previous board** (defaults `Ctrl+Alt+PgDn` / `Ctrl+Alt+PgUp`), **Mic mute** (unbound by
  default). *(Default keys are my call.)*

### Hotkeys
- `RegisterHotKey` on a dedicated thread (same as BettrFTHR). Supported keys: main block,
  numpad, F1-F24 (F13-F24 for macro keys), with modifier layers **Plain, Ctrl, Alt, Shift**.
- A registered hotkey swallows that key system-wide. Binding something on the **Plain**
  layer (e.g. `W`) shows a warning that it will stop reaching games. Numpad and the modifier
  layers are the recommended places.
- Only the live board's keys (plus global keys) are registered. Switching boards unregisters
  and registers the sets. If registration fails (another app owns the combo), the key shows
  as conflicted in the Keys view.

### Boards
- The library is shared; a board holds an ordered list of pads (sound refs) and key bindings
  (key → sound ref). The same sound can sit on several boards with different keys.
- A board can be linked to one or more game executables (picked from running processes).
  A foreground watcher (polling about once a second) makes that board live when a linked exe
  is in the foreground. Boarder **stays** on that board after you alt-tab away (so pressing
  keys while in Discord still uses the game's board) until another linked game comes to the
  foreground or you switch manually. *(My call.)*
- Every board switch shows a short toast and updates the tray tooltip and menu.

### Push-to-talk and noise suppression
- If Discord or the game uses push-to-talk, VAC only transmits while PTT is held. Setting:
  **"Hold this key while a sound plays"** (SendInput key down on first voice, key up after
  the last voice ends). Off by default. Discord reads synthetic input fine; some games with
  kernel anti-cheat ignore injected keys, so for in-game voice PTT this is best-effort and
  documented as a known limitation (voice activation is the reliable setup).
- First-run setup tells the user to turn off Discord's noise suppression (Krisp) for the VAC
  input, or it will filter sounds out.

### Market
- One search bar; results from MyInstants and Freesound merged into one list, each tagged
  with its source. Each source fails independently (if MyInstants' markup changes, Freesound
  results still show, with an inline notice for the broken source).
- **MyInstants:** HTTP fetch of the site's search page from Rust (`reqwest`), HTML parsed
  for title and MP3 URL. No official API; parser isolated so it is easy to fix.
- **Freesound:** official API v2 text search with an API key; preview MP3 (HQ) is what gets
  downloaded (full originals require OAuth; not needed). The key is **never committed**: it
  is read from a `FREESOUND_API_KEY` env var at build time and baked into the binary, and
  Settings can override it with a personal key. With no key at all, the Freesound source
  shows an inline "add a key" state and MyInstants still works. *(My call.)* Attribution
  (author, license, URL) is stored with the sound.
- MyInstants scraping was accepted knowingly (unofficial, may break); no feature flag.
- **Preview plays on the monitor only, never into the call.**
- **Add** downloads the file into the library, adds a pad to the live board, and offers
  "bind a key" (opens the Keys view with that sound picked up for dragging).

### Import
- Drop files onto the window (or onto a specific pad or key), or use a file picker.
- Formats: MP3, WAV, OGG, FLAC, MP4/M4A. For files with several audio tracks (BettrFTHR
  clips: Mix, then one track per source), a track picker lists them by name, with a preview
  of each. The builder must verify early that `symphonia`'s MP4 demuxer exposes every audio
  track of a BettrFTHR clip; if not, fall back to a small MP4 track demux of our own (only
  AAC-in-MP4 needs to be supported) feeding symphonia's AAC decoder.
- After import (and anytime via right-click → Edit): the **trim editor** with waveform,
  start/end handles, preview (monitor only), name, volume, normalize toggle.
- Library files are copied into `%APPDATA%\dev.boarder.app\sounds\`. For MP4 imports only
  the chosen audio track is extracted and stored; the video is not kept. (Storage format is
  left to the builder.)

### Persistence
- `%APPDATA%\dev.boarder.app\`: `settings.json`, `library.json` (sounds: id, name, file,
  duration, source + source URL/attribution, trim, volume, normalize gain), `boards.json`
  (boards, pads, bindings, linked exes, which board is live), `sounds\`.
- Atomic writes (write `*.tmp`, rename).

## UI

Dark only, same neutrals, fonts, radii and "one accent" rule as BettrFTHR. Accent: orange
`#ff7a45` so the two apps are distinguishable. *(My call.)* Mockup reference: direction A
(pads) and B (keyboard) from the brainstorm.

```
┌ Boarder ─────────────────────────── [Pads | Keys] ─ ⚙ ─ – × ┐
│ Boards     │                                                 │
│ ● Main     │  Pads: tiles (name, key chip, duration), click to │
│   Valorant │        play, drag to reorder, playing tile fills  │
│   Friends  │  Keys: keyboard + layer tabs (Plain/Ctrl/Alt/     │
│ + New      │        Shift/Numpad); drag sounds onto keys;      │
│            │        "Unbound" strip expands into a searchable  │
│ Market     │        library with waveforms                     │
│ Settings   │                                                   │
├────────────┴──────────────────────────────────────────────────┤
│ Mic ▬▬ → VAC     Monitor ▬▬▬                 ■ Stop all  Pause │
└───────────────────────────────────────────────────────────────┘
```

- **Left rail:** boards (live board marked; right-click: rename, link game, delete), then
  Market and Settings.
- **Pads view:** tile grid; empty state invites dropping a file or opening the Market.
- **Keys view:** physical keyboard per layer; bound keys show the sound name and an accent
  edge; free keys are plain; conflicted keys are marked; the playing key fills as it plays.
- **Bottom bar (always visible):** mic level meter, VAC device, monitor volume, Stop all.
- **Market view:** search, merged results with source tag, duration, preview, Add.
- **Settings:** devices (mic, VAC output, monitor), volumes (mic gain, sounds-to-call,
  monitor), global hotkeys, PTT helper, Freesound key, start with Windows.
- **First run:** pick mic, auto-detect the VAC device (e.g. names containing "Line" or
  "Virtual Audio Cable"), pick monitor, play a test sound, Discord setup tips.
- **Tray:** open, live board (submenu to switch), stop all, quit. Icon shows a warning state
  when a device is missing.
- Full state coverage: empty board, empty search, market source down, download failed,
  device missing, hotkey conflict, import of an unsupported or corrupt file.

## Distribution

Unsigned per-user NSIS installer, like BettrFTHR (SmartScreen warning accepted for v1). No
auto-updater in v1. *(My calls.)*

## Left to the builder

- Exact crates beyond the ones named, IPC command/event shapes, component structure.
- Waveform rendering approach, normalization algorithm (peak vs. loudness), compressed vs.
  lossless storage of imported sounds.
- MyInstants parsing details. (The Freesound key itself comes from the owner, who registers
  it on freesound.org.)
- Test strategy (engine mixer and decoder are the priority for automated tests).
- Icon and app branding beyond the accent colour.

## Implementation notes (v0.1)

Where the build deviates from or settles points of this design:

- **Resampling:** `rubato` was dropped. Real-time paths (device rate conversion, mic drift
  correction) use a small streaming 4-point Hermite resampler whose ratio can change every
  block; imports use an offline windowed-sinc resampler. Both are in `crates/engine/src/resample.rs`
  with tests (tone accuracy, fixed delay).
- **Storage format:** every sound is stored as 48 kHz 16-bit stereo WAV. Playback never
  decodes or resamples, and streaming the tail of long sounds is a plain file read.
- **Drift control:** the mic ring is held near one mic callback + one output block + 2 ms by
  nudging the resampler ratio (max ±0.5%); a 4x overfill drops the excess at once; an
  underrun re-primes the cushion. Tested with a mic running 0.3% fast for 60 s.
- **MP4 tracks:** Symphonia exposes every audio track of a BettrFTHR clip; track names come
  from the MP4 `hdlr` boxes (a tiny box walker in `decode.rs`). Verified on a real clip
  (Mix, Game, Mic).
- **Stream errors:** xruns and default-device route changes are logged, not treated as
  failures; everything else rebuilds the stream.
- **Tauri** is pinned to 2.12 (2.13 conflicts with the dialog plugin's GTK dependency).
- **Clicking a board makes it live** (what you see is what your hotkeys play).
- `BOARDER_DATA_DIR` overrides the data folder (test runs).
