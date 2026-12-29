# zsMixer: Software and Tech Stack Documentation

Working name: zsMixer. Status: design draft 0.1, December 25, 2026. Target platform: Windows 10 (2004+) and Windows 11. Language: Rust.

## 1. What this software is

zsMixer is a small background Windows application that automatically adjusts the volume of Spotify while the user plays a game. It listens to the game’s audio and to the player’s input activity, decides what kind of moment the player is in, and sets Spotify’s volume to match.

The user sets three volume levels once. After that the app runs in the background while its desktop window provides live status and settings.

| Moment in the game | How the app recognizes it | Music volume |
| --- | --- | --- |
| Quiet gameplay, little or no game sound | Game audio level below threshold | Max |
| Cutscene | Game audio present, and no keyboard, mouse or gamepad input for N seconds | Low |
| In-game dialogue | Game audio present, player is active, speech detected in game audio | Mid |
| Anything else | Default | Max |

## 2. Goals and non-goals

### Goals

- Adjust Spotify volume automatically and smoothly based on what is happening in the game.
- Minimal footprint: very low RAM, near-zero CPU, no noticeable effect on game performance.
- Detect the game automatically, with user-configurable overrides.
- Treat keyboard, mouse and gamepad as player input.
- Simple desktop interface for live status and configuration.
- Safe with anti-cheat: the app only reads audio sessions and input idle state and never touches the game process.

### Non-goals

- No integration with the Spotify Web API (it requires Premium and adds latency).
- No control of other music players in the first version.
- No themes or visualizations.
- No injection into, hooking of or reading memory from any game.
- No cross-platform support.

## 3. Behavior in detail

### 3.1 States

The controller is always in one of three states, each mapped to a target Spotify volume.

- **Max**: the player’s normal music volume.
- **Mid**: reduced volume so in-game dialogue is easy to hear.
- **Low**: strongly reduced volume for cutscenes.

### 3.2 Decision inputs

- **Game peak level**: the smoothed peak meter of the game’s audio session, from 0.0 to 1.0.
- **Idle time**: seconds since the last keyboard, mouse or gamepad input, whichever is most recent.
- **Speech flag**: true when the dialogue detector believes speech is present in the game’s audio.
- **Game active flag**: true when a game has been detected and is producing an audio session.

### 3.3 Rules

1. If no game is active, Spotify stays at its original volume and the app does nothing.
2. If the game peak is below the quiet threshold, the state is Max.
3. If the game peak is above the threshold and idle time exceeds the cutscene delay, the state is Low.
4. If the game peak is above the threshold, the player is active, and the speech flag is true, the state is Mid.
5. Otherwise the state is Max.

### 3.4 Stability

Raw signals are noisy, so the controller adds protection against flicker.

- Every transition has its own enter delay and exit delay. For example, entering Low requires the condition to hold for about 1.5 seconds, and leaving Low requires it to be false for about 3 seconds.
- Volume changes are applied as a fade of 300 to 800 ms, never as a jump.
- Peak values are smoothed with a short moving average.

### 3.5 Lifecycle

- On start, the app records Spotify’s current session volume as the original volume.
- On exit, or when the game closes, it restores Spotify to the original volume.
- If Spotify is not running, the app waits and attaches when it appears.

## 4. Tech stack

| Layer | Choice | Why |
| --- | --- | --- |
| Language | Rust (stable, 2021 edition or newer) | Native binary, no runtime or garbage collector, lowest footprint, predictable latency |
| Windows APIs | `windows` crate | Official bindings for Core Audio, Win32 input, XInput and process APIs |
| Per-process audio capture | `wasapi` crate | Supports process loopback capture, needed for speech detection |
| Desktop UI | Tauri 2 with vanilla HTML, CSS, and JavaScript | Native Windows window with a small web frontend and Rust backend |
| Config | `serde` and `toml` | Human-editable config with typed parsing |
| Logging | `tracing` with a rolling file appender | Structured logs with negligible overhead when level is low |
| Speech detection (candidates) | Loudness heuristic, WebRTC VAD crate, Silero VAD via `ort` | Chosen by testing, see section 8 |
| Build | Cargo, release profile with LTO, one codegen unit, panic abort | Smallest and fastest binary |
| Packaging | Single `.exe`, optional installer later | Portable and simple |

### Windows APIs used

- **Core Audio (WASAPI) audio sessions**: enumerate per-application sessions on the default output device, read each session’s peak meter, and set a session’s volume.
- **Process loopback capture**: capture only the game’s audio stream (Windows 10 version 2004 and later).
- **GetLastInputInfo**: system-wide keyboard and mouse idle time.
- **XInput**: gamepad state for controller slots 0 to 3.
- **Process and window APIs**: map sessions to executables, find the foreground window, detect fullscreen or borderless windows.

## 5. Architecture

### 5.1 Threads

The app runs a Tauri UI thread and a background engine thread, with a separate input polling thread.

1. **Engine thread**: refreshes audio sessions, detects game audio and speech, runs the state machine, applies volume fades, and sends status events to the window.
2. **Input thread**: polls keyboard and mouse idle time and gamepad state about every 100 ms.
3. **Tauri thread**: serves the window, handles UI commands, validates/saves settings, and coordinates shutdown.

### 5.2 Data flow

The engine thread reads input state and audio sessions, decides the target state, and calls the volume setter. The Tauri window receives periodic status events and sends validated settings updates to the engine thread.

### 5.3 Modules

| Module | Responsibility |
| --- | --- |
| `audio` | Enumerate sessions, map to processes, read peaks, get and set volume |
| `game_detect` | Choose which process is the game |
| `input` | Keyboard, mouse and gamepad idle tracking |
| `speech` | `Detector` trait and its implementations |
| `controller` | State machine, delays, fades |
| `config` | Load, validate, and save settings |
| `runtime` | Audio engine lifecycle, status events, live config updates |
| `main` | Tauri startup, commands, and shutdown |

## 6. Components

### 6.1 Audio sessions

Windows exposes one audio session per application. The app enumerates sessions on the default render device, resolves each to its process, and holds handles to the Spotify session and the game session. Spotify may use several helper processes, so the app matches the Spotify process tree rather than one executable name. The app re-enumerates when sessions are created or destroyed and when the default output device changes, for example when headphones are plugged in.

### 6.2 Game detection

Detection is automatic, with user overrides.

**Automatic rules**

- A candidate is a process with an active audio session that is not on the exclude list. Spotify, Discord, browsers, and system processes are excluded by default.
- A candidate scores higher if its window is in the foreground, and higher still if that window is fullscreen or borderless fullscreen.
- Once chosen, the game stays locked while its session remains active, and the app re-evaluates when it exits.

**User configuration**

- `include`: executables always treated as games.
- `exclude`: executables never treated as games.
- Overrides take priority over automatic detection.

### 6.3 Input activity

- **Keyboard and mouse**: `GetLastInputInfo` gives the tick of the last input. Idle time is current tick minus that value.
- **Gamepad**: the app polls XInput slots 0 to 3 and compares the packet number to detect changes. Small stick drift is filtered by a configurable deadzone so a resting controller does not count as activity.
- **Combined idle time** is the minimum idle time across all sources.

Limitation: XInput covers Xbox-compatible controllers. Controllers that appear only as generic HID devices may need a later addition through Raw Input.

### 6.4 Speech detection

The speech module defines a `Detector` trait so implementations can be swapped. It receives audio frames from the game’s loopback capture and returns a speech flag. Loopback capture only runs while game audio is above the quiet threshold, so the cost is zero in silence. The detector to ship is decided by the test plan in section 8.

### 6.5 Volume control

Spotify’s volume is set through its audio session, which works on free and Premium accounts and takes effect immediately. The setter applies a fade by stepping the volume at a fixed rate toward the target. Volumes are expressed as fractions of the original Spotify session volume or as absolute values, selectable in the config.

### 6.6 Desktop UI and configuration

The Tauri window shows the detected game, current mix state, game audio level, Spotify session count, and runtime errors. Its settings editor covers volume levels, thresholds, transition timing, gamepad deadzone, game include/exclude lists, and volume restoration. Saving validates and writes `%APPDATA%\zsMixer\config.toml`, then applies the updated settings to the running engine. System-tray controls and launch-at-login remain deferred.

## 7. Configuration reference

Values are proposed starting points and are expected to change after testing.

| Key | Meaning | Proposed default |
| --- | --- | --- |
| `volume.max` | Volume in Max state | 100 |
| `volume.mid` | Volume in Mid state | 50 |
| `volume.low` | Volume in Low state | 20 |
| `thresholds.quiet_peak` | Game peak below this counts as quiet | 0.02 |
| `timing.cutscene_idle_secs` | Idle seconds before a cutscene is assumed | 8 |
| `timing.enter_low_ms` | Hold time to enter Low | 1500 |
| `timing.exit_low_ms` | Hold time to leave Low | 3000 |
| `timing.enter_mid_ms` | Hold time to enter Mid | 600 |
| `timing.exit_mid_ms` | Hold time to leave Mid | 2000 |
| `timing.fade_ms` | Fade duration | 500 |
| `input.gamepad_deadzone` | Stick change ignored below this | 0.15 |
| `games.include` | Executables always treated as games | empty |
| `games.exclude` | Executables never treated as games | built-in list |
| `app.start_with_windows` | Launch at login | false |
| `app.restore_on_exit` | Restore Spotify volume on exit | true |
| `speech.detector` | Which detector to use | decided by testing |

Example:

```toml
[volume]
max = 100
mid = 50
low = 20

[thresholds]
quiet_peak = 0.02

[timing]
cutscene_idle_secs = 8
fade_ms = 500

[games]
include = ["eldenring.exe"]
exclude = ["chrome.exe", "discord.exe"]
```

## 8. Dialogue detection test plan

Telling speech from music and effects in game audio is the hardest part of the project, so the detector is chosen by measurement rather than assumption.

### 8.1 Candidates

1. **Loudness heuristic**: uses level and its variation over time. Simplest and cheapest, least accurate.
2. **WebRTC VAD**: lightweight classical voice activity detector. Fast, moderate accuracy, can be fooled by loud effects.
3. **Silero VAD**: small neural model run through ONNX Runtime. Most accurate, with a higher CPU and memory cost and an added dependency.

### 8.2 Method

- Build a test bench tool that records, for each game session, the peak, RMS, and each detector’s output, together with manual labels. The tester presses a hotkey while dialogue is playing.
- Record several genres: story-driven games, shooters, open-world games, and games with vocal soundtracks.
- Include hard cases: sung vocals in music, crowd noise, radio chatter, and explosions.

### 8.3 Metrics

- False positive rate, which is music or effects flagged as speech and causes wrong ducking. This is weighted most heavily.
- False negative rate, which is dialogue missed.
- Latency from speech start to detection.
- CPU and RAM cost of each detector.

### 8.4 Decision rule

Choose the cheapest detector that meets the accuracy target across the test set. If Silero is required, load it only when the game’s audio is active, and keep its footprint within the performance budget.

## 9. Performance targets

| Metric | Target |
| --- | --- |
| Idle RAM (no game) | Under 10 MB |
| RAM with game active, loopback on | Under 30 MB with heuristic or WebRTC, under 80 MB with Silero |
| CPU, no game | Effectively 0% |
| CPU, game active | Under 1% on a modern desktop CPU, excluding the speech model |
| Reaction time to state change | Under 300 ms after the hold delay |
| Binary size | Under 10 MB without the neural model |

Techniques: no heap allocation in the hot loops, event-driven session notifications where Windows provides them, meter polling at about 20 Hz, loopback capture only when needed, and release builds with LTO.

## 10. Requirements and compatibility

- Windows 10 version 2004 or later, or Windows 11, for per-process loopback capture.
- Spotify desktop app on Windows. Free and Premium accounts both work because control goes through the audio session.
- Games that output audio through the standard Windows audio stack. Exclusive-mode audio that bypasses shared sessions may not be visible.
- No administrator rights required.

## 11. Risks and mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Speech detection is unreliable in games with loud music or effects | Wrong ducking | Test bench, hysteresis, user-selectable detector, option to disable Mid state |
| Game auto-detection picks the wrong process | Music not ducked or ducked at the wrong time | Include and exclude lists, exclude defaults, lock-on behavior |
| Spotify uses several helper processes | Volume change misses the real session | Match the whole process tree |
| Output device change breaks session handles | App stops working after plugging in headphones | Re-enumerate on device and session notifications |
| Games with long quiet scenes and little input | Incorrect cutscene assumption | Combine idle time with audio presence, configurable delay |
| Anti-cheat concerns | Ban risk | App never hooks, injects or reads game memory, and only reads audio sessions and input idle time |
| Generic HID controllers not seen by XInput | Cutscene falsely detected while using the controller | Add Raw Input support later |
| Fullscreen exclusive audio | Game not visible to the app | Document as a limitation |

## 12. Implementation phases

1. **Audio sessions**: project setup, session enumeration, read peak, set Spotify volume. Done when a test binary prints the game’s peak and changes Spotify’s volume.
2. **Game auto-detection**: candidate scoring, include and exclude lists, lock-on logic.
3. **Input activity**: keyboard and mouse idle time, XInput polling with deadzone.
4. **State machine**: states, hold delays, fades, restore on exit.
5. **Dialogue detection test bench**: recorder, labeling hotkey, detector comparison, decision.
6. **Desktop UI and configuration**: Tauri window, TOML settings editor, live config updates.
7. **Hardening and performance**: device changes, missing Spotify, logging, memory and CPU profiling, release build tuning.

## 13. Decisions log

| Decision | Choice |
| --- | --- |
| Language | Rust, chosen for overall performance over build speed |
| Interface | Tauri desktop dashboard and settings editor |
| Spotify control | Per-application audio session volume, not the Web API |
| Game detection | Automatic, with custom include and exclude configuration |
| Player activity input | Keyboard, mouse and gamepad |
| Dialogue detection | Undecided, to be selected through the test plan in section 8 |

## 14. Glossary

- **Audio session**: Windows’ per-application audio stream entry, with its own volume and meter.
- **Peak meter**: the current loudest sample level of a session, from 0.0 to 1.0.
- **Loopback capture**: recording the audio an application sends to the output device.
- **VAD**: voice activity detection, an algorithm that decides whether audio contains speech.
- **Hysteresis**: requiring a condition to hold for some time before changing state, to prevent flicker.
- **Ducking**: temporarily lowering one audio source so another can be heard.
- **XInput**: the Windows API for Xbox-compatible gamepads.
