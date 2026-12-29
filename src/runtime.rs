use crate::audio;
use crate::config::Config;
use crate::controller::{self, State};
use crate::{game_detect, input, speech};
use anyhow::Context;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tracing::{error, info, warn};

/// Below this the game is silent; anything louder is worth listening to.
const MIN_DETECT_PEAK: f32 = 0.001;

enum EngineCommand {
    UpdateConfig(Config),
    Shutdown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub running: bool,
    pub state: State,
    pub game: Option<String>,
    pub game_peak: f32,
    pub spotify_sessions: usize,
    pub music_peak: f32,
    pub music_volume: f32,
    pub chat_peak: f32,
    pub error: Option<String>,
}

impl Default for RuntimeStatus {
    fn default() -> Self {
        Self {
            running: false,
            state: State::Max,
            game: None,
            game_peak: 0.0,
            spotify_sessions: 0,
            music_peak: 0.0,
            music_volume: 1.0,
            chat_peak: 0.0,
            error: None,
        }
    }
}

pub struct Runtime {
    commands: Sender<EngineCommand>,
    status: Arc<Mutex<RuntimeStatus>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Runtime {
    pub fn spawn(app: AppHandle) -> Self {
        let (commands, receiver) = mpsc::channel();
        let status = Arc::new(Mutex::new(RuntimeStatus::default()));
        let worker_status = status.clone();
        let worker = thread::spawn(move || {
            if let Err(error) = run_engine(app.clone(), receiver, worker_status.clone()) {
                error!("zsMixer runtime stopped: {error:#}");
                let failed = RuntimeStatus {
                    error: Some(format!("{error:#}")),
                    ..RuntimeStatus::default()
                };
                if let Err(status_error) = update_status(&app, &worker_status, failed) {
                    error!("could not publish runtime failure to the window: {status_error:#}");
                }
            }
        });
        Self {
            commands,
            status,
            worker: Mutex::new(Some(worker)),
        }
    }

    pub fn status(&self) -> anyhow::Result<RuntimeStatus> {
        self.status
            .lock()
            .map(|status| status.clone())
            .map_err(|error| anyhow::anyhow!("runtime status lock poisoned: {error}"))
    }

    /// Stops the engine and waits for it to restore volumes. Safe to call twice.
    pub fn shutdown(&self) {
        let _ = self.commands.send(EngineCommand::Shutdown);
        let worker = self.worker.lock().ok().and_then(|mut worker| worker.take());
        if let Some(Err(error)) = worker.map(JoinHandle::join) {
            error!("zsMixer runtime worker panicked: {error:?}");
        }
    }

    pub fn apply_config(&self, config: Config) -> anyhow::Result<()> {
        self.commands
            .send(EngineCommand::UpdateConfig(config))
            .context("send updated settings to the audio engine")
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_engine(
    app: AppHandle,
    receiver: Receiver<EngineCommand>,
    status: Arc<Mutex<RuntimeStatus>>,
) -> anyhow::Result<()> {
    let mut config = Config::load()?;
    let mut backend = audio::AudioBackend::new().context("initialize Windows audio")?;
    backend.set_restore_on_drop(config.app.restore_on_exit);

    let running = Arc::new(AtomicBool::new(true));
    let deadzone = Arc::new(AtomicU32::new(config.input.gamepad_deadzone.to_bits()));
    let input_tracker = Arc::new(Mutex::new(input::InputTracker::default()));
    let input_thread = input::spawn(input_tracker.clone(), running.clone(), deadzone.clone());
    let mut detector = speech::SpeechDetector::new();
    let mut controller = controller::Controller::new(&config);
    let mut ceiling = controller::VoiceCeiling::default();
    let mut selector = game_detect::GameSelector::new(&config.games);
    let mut last_log = Instant::now();
    let mut last_status = None;
    let mut last_speech_error = None;
    let mut current_error = None;
    let mut sessions = Vec::with_capacity(16);

    info!("zsMixer desktop runtime started");
    let loop_result = (|| -> anyhow::Result<()> {
        update_status(
            &app,
            &status,
            RuntimeStatus {
                running: true,
                ..RuntimeStatus::default()
            },
        )?;
        while running.load(Ordering::Acquire) {
            loop {
                match receiver.try_recv() {
                    Ok(EngineCommand::UpdateConfig(updated)) => {
                        updated.validate()?;
                        backend.set_restore_on_drop(updated.app.restore_on_exit);
                        deadzone.store(updated.input.gamepad_deadzone.to_bits(), Ordering::Relaxed);
                        selector.update_config(&updated.games);
                        if updated.app.enabled && !config.app.enabled {
                            controller = controller::Controller::new(&updated);
                        } else {
                            controller.update_config(&updated, Instant::now());
                        }
                        config = updated;
                        detector.stop();
                        current_error = None;
                    }
                    Ok(EngineCommand::Shutdown) | Err(TryRecvError::Disconnected) => {
                        running.store(false, Ordering::Release);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
            if !running.load(Ordering::Acquire) {
                break;
            }

            if !config.app.enabled {
                detector.stop();
                if let Err(error) = backend.release() {
                    warn!("could not restore Spotify volume: {error:#}");
                    current_error = Some(format!("Could not restore Spotify volume: {error:#}"));
                }
                publish_if_due(
                    &app,
                    &status,
                    &mut last_status,
                    RuntimeStatus {
                        error: current_error.clone(),
                        ..RuntimeStatus::default()
                    },
                )?;
                thread::sleep(Duration::from_millis(200));
                continue;
            }

            if let Err(error) = backend.refresh_sessions(&mut sessions) {
                warn!("audio session refresh failed: {error:#}");
                current_error = Some(format!("Audio session refresh failed: {error:#}"));
                publish_if_due(
                    &app,
                    &status,
                    &mut last_status,
                    RuntimeStatus {
                        running: true,
                        error: current_error.clone(),
                        ..RuntimeStatus::default()
                    },
                )?;
                thread::sleep(Duration::from_millis(500));
                continue;
            }
            current_error = None;

            let game = selector
                .select(&sessions)
                .and_then(|pid| sessions.iter().find(|session| session.process_id == pid));
            let input_idle = input_tracker
                .lock()
                .map_err(|error| anyhow::anyhow!("input tracker lock poisoned: {error}"))?
                .idle_for();

            let speech_present = if let Some(game) = game.as_ref() {
                if game.peak >= MIN_DETECT_PEAK {
                    match detector.detect(game.process_id, config.speech.engine) {
                        Ok(value) => {
                            last_speech_error = None;
                            value
                        }
                        Err(error) => {
                            if last_speech_error.is_none_or(|last: Instant| {
                                last.elapsed() >= Duration::from_secs(5)
                            }) {
                                warn!("game loopback capture unavailable: {error:#}");
                                last_speech_error = Some(Instant::now());
                            }
                            current_error =
                                Some(format!("Dialogue detection unavailable: {error:#}"));
                            false
                        }
                    }
                } else {
                    detector.stop();
                    false
                }
            } else {
                detector.stop();
                false
            };

            let voice_ceiling = match game {
                Some(game) => {
                    let voice = game.peak * backend.volume(game).unwrap_or(1.0);
                    let music = sessions.iter().filter(|session| session.is_spotify).fold(
                        0.0,
                        |level: f32, session| {
                            let original = backend.original_volume(session).unwrap_or(1.0);
                            level.max(session.peak * original)
                        },
                    );
                    ceiling.update(speech_present, voice, music)
                }
                None => {
                    ceiling = controller::VoiceCeiling::default();
                    1.0
                }
            };

            let signals = controller::Signals {
                game_active: game.is_some(),
                game_peak: game.as_ref().map_or(0.0, |session| session.peak),
                input_idle,
                speech_present,
                voice_ceiling,
            };
            let decision = controller.update(signals, Instant::now());

            let spotify = sessions.iter().filter(|session| session.is_spotify);
            if let Some(error) = apply_each(spotify, |session| {
                let original = backend.original_volume(session)?;
                backend.set_volume(session, original * decision.volume_fraction)
            }) {
                current_error = Some(format!("Could not set Spotify volume: {error}"));
            }

            if last_log.elapsed() >= Duration::from_secs(2) {
                info!(
                    state = ?decision.state,
                    game = game.as_ref().map(|session| session.executable.as_ref()).unwrap_or("none"),
                    spotify_sessions = sessions.iter().filter(|session| session.is_spotify).count(),
                    peak = game.as_ref().map_or(0.0, |session| session.peak),
                    "controller status"
                );
                last_log = Instant::now();
            }

            publish_if_due(
                &app,
                &status,
                &mut last_status,
                RuntimeStatus {
                    running: true,
                    state: decision.state,
                    game: game.map(|session| session.executable.to_string()),
                    game_peak: game.map_or(0.0, |session| session.peak),
                    spotify_sessions: sessions.iter().filter(|session| session.is_spotify).count(),
                    music_peak: peak_of(&sessions, |session| session.is_spotify),
                    music_volume: decision.volume_fraction,
                    chat_peak: peak_of(&sessions, |session| {
                        session.executable.eq_ignore_ascii_case("discord.exe")
                    }),
                    error: current_error.clone(),
                },
            )?;
            thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    })();

    running.store(false, Ordering::Release);
    detector.stop();
    if let Err(join_error) = input_thread.join() {
        error!("input worker panicked: {join_error:?}");
    }
    let restore_result = if config.app.restore_on_exit {
        backend.restore_original_volumes()
    } else {
        Ok(())
    };
    if restore_result.is_ok() {
        backend.set_restore_on_drop(false);
    }
    match (loop_result, restore_result) {
        (Ok(()), Ok(())) => {
            update_status(
                &app,
                &status,
                RuntimeStatus {
                    running: false,
                    ..RuntimeStatus::default()
                },
            )?;
            Ok(())
        }
        (Err(loop_error), Err(restore_error)) => {
            error!("volume restoration also failed: {restore_error:#}");
            Err(loop_error)
        }
        (Err(loop_error), Ok(())) => Err(loop_error),
        (Ok(()), Err(restore_error)) => Err(restore_error),
    }
}

/// A session can vanish mid-tick; that must not end the engine.
fn apply_each<T>(
    items: impl IntoIterator<Item = T>,
    mut apply: impl FnMut(T) -> anyhow::Result<()>,
) -> Option<String> {
    let mut failure = None;
    for item in items {
        if let Err(error) = apply(item) {
            tracing::debug!("audio session update failed: {error:#}");
            failure = Some(format!("{error:#}"));
        }
    }
    failure
}

fn peak_of(
    sessions: &[audio::AudioSession],
    matches: impl Fn(&audio::AudioSession) -> bool,
) -> f32 {
    sessions
        .iter()
        .filter(|session| matches(session))
        .fold(0.0, |peak, session| peak.max(session.peak))
}

fn publish_if_due(
    app: &AppHandle,
    shared: &Arc<Mutex<RuntimeStatus>>,
    last_status: &mut Option<Instant>,
    status: RuntimeStatus,
) -> anyhow::Result<()> {
    if last_status.is_none_or(|last| last.elapsed() >= Duration::from_millis(100)) {
        update_status(app, shared, status)?;
        *last_status = Some(Instant::now());
    }
    Ok(())
}

fn update_status(
    app: &AppHandle,
    shared: &Arc<Mutex<RuntimeStatus>>,
    status: RuntimeStatus,
) -> anyhow::Result<()> {
    let snapshot = {
        let mut current = shared
            .lock()
            .map_err(|error| anyhow::anyhow!("runtime status lock poisoned: {error}"))?;
        *current = status;
        current.clone()
    };
    if let Err(error) = app.emit("runtime-status", snapshot) {
        tracing::debug!("could not notify the window about runtime status: {error}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_failing_session_does_not_stop_the_others() {
        let mut applied = Vec::new();
        let error = apply_each([1, 2], |session| {
            anyhow::ensure!(session != 1, "vanished");
            applied.push(session);
            Ok(())
        });
        assert_eq!(applied, [2]);
        assert!(error.is_some_and(|error| error.contains("vanished")));
    }
}
