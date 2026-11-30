# Boarder

[![Licence: NPZ-SL-1.0](https://img.shields.io/badge/licence-NPZ--SL--1.0-dc2626)](https://github.com/H4ck3rPr0G4m3r/licence/blob/v1.0/LICENSE.md)

A free, light soundboard for Windows. Your mic and your sounds go into one virtual audio
cable, so friends in a Discord call or teammates in in-game voice hear both as your voice.
No ads, no account, no subscription, not bundled inside anything.

- **One hotkey per sound**, on modifier layers (Alt+2, Ctrl+F, Num7, F13...).
- **Boards**: one is live at a time, so `Alt+1` can be a different sound per game. A board
  can be linked to games and becomes live when that game is in the foreground.
- **Market**: search MyInstants and Freesound, preview on your headphones only, one click
  to add.
- **Import**: drop MP3, WAV, OGG, FLAC or a video clip. Multi-track clips (BettrFTHR records
  Mix, Game, Mic...) let you pick the track. Trim, name, done.
- **Two views of a board**: Pads (tiles) and Keys (your actual keyboard, in your layout).
- **Light**: closing the window destroys the web view; the audio engine, hotkeys and tray
  keep running in a small Rust process.

Design: [`docs/superpowers/specs/2026-11-24-boarder-design.md`](docs/superpowers/specs/2026-11-24-boarder-design.md).

## Setup

You need a virtual audio cable (Virtual Audio Cable, or VB-CABLE). Boarder plays into the
cable's playback side ("Line 1"); Discord or the game uses the cable's recording side as
its microphone. The first-run guide walks through it:

1. Pick your microphone, the cable, and your headphones.
2. In Discord: Input Device = the cable, Noise Suppression = None (Krisp removes sound
   effects).
3. Push-to-talk users: pick a mode in Settings. Boarder can hold your PTT key while a sound
   plays (Discord), do push-to-talk itself (voice app on open mic), or queue sounds: a sound
   key queues the sound and your next press of the PTT key plays it (works in any game).

## Building

```sh
cd app && npm install
npx tauri dev      # development
npx tauri build    # installer: target/release/bundle/nsis/Boarder_<version>_x64-setup.exe
```

Freesound search needs an API key ([apply here](https://freesound.org/apiv2/apply/)). Either
paste it in Settings, or bake one into a build with `FREESOUND_API_KEY=... npx tauri build`.
Keys are never committed.

Data lives in `%APPDATA%\dev.boarder.app\` (`settings.json`, `library.json`, `boards.json`,
and `sounds\`, every sound stored as 48 kHz 16-bit stereo WAV). Set `BOARDER_DATA_DIR` to
run against a different folder (useful for testing). Such a test run skips the
single-instance check, so it can run next to an installed copy; give it its own WebView2
profile too with `WEBVIEW2_USER_DATA_FOLDER`.

### Checks

```sh
cargo test --workspace
cd app && npx tsc --noEmit
```

For UI checks without touching the mouse, start the dev app with
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223` and drive it with
`node tools/cdp.mjs eval|shot|call ...`. `cargo run -p boarder-engine --example cablecheck -- "Line 1" 3`
records the cable's recording side and prints peak levels, to confirm sounds reach the call.

## Layout

```
crates/engine     audio engine (no Tauri): devices, mixer, mic drift correction, decoding,
                  resampling, sound files, global hotkeys, push-to-talk key presses
app/src-tauri     app shell: boards, library, market, game watcher, tray, commands
app/src           React UI
```

## Licence

Copyright © 2026 Nagy Péter Zalán (H4ck3r_pr0_g4m3r).

This project is licensed under the
[NPZ Source Licence 1.0](https://github.com/H4ck3rPr0G4m3r/licence/blob/v1.0/LICENSE.md)
([summary](https://github.com/H4ck3rPr0G4m3r/licence/blob/v1.0/SUMMARY.md)).
You may use and modify it for personal use. You may publish your own
project based on it only if you have changed it substantially and you
give credit. Commercial use requires permission. Email
nagy.peter.zalan@gmail.com.

Dependencies (Tauri, cpal, Symphonia, React, Geist, Phosphor and others) keep their own
licences.
