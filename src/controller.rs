use crate::config::Config;
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Max,
    Mid,
    Low,
}

#[derive(Clone, Copy, Debug)]
pub struct Signals {
    pub game_active: bool,
    pub game_peak: f32,
    pub input_idle: Duration,
    pub speech_present: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Decision {
    pub state: State,
    pub volume_fraction: f32,
}

pub struct Controller {
    config: Config,
    state: State,
    pending: Option<(State, Instant)>,
    current_volume: f32,
    fade_start: f32,
    fade_target: f32,
    fade_started: Instant,
}

impl Controller {
    pub fn new(config: &Config) -> Self {
        let now = Instant::now();
        Self {
            config: config.clone(),
            state: State::Max,
            pending: None,
            current_volume: config.volume.max / 100.0,
            fade_start: config.volume.max / 100.0,
            fade_target: config.volume.max / 100.0,
            fade_started: now,
        }
    }

    pub fn update(&mut self, signals: Signals, now: Instant) -> Decision {
        let desired = self.desired_state(signals);
        if desired == self.state {
            self.pending = None;
        } else {
            let since = match self.pending {
                Some((pending, since)) if pending == desired => since,
                _ => {
                    self.pending = Some((desired, now));
                    now
                }
            };
            if now.duration_since(since) >= self.transition_delay(desired) {
                self.state = desired;
                self.pending = None;
                self.fade_start = self.current_volume;
                self.fade_started = now;
            }
        }

        let target = if !signals.game_active && self.state == State::Max {
            1.0
        } else {
            self.volume_for(self.state)
        };
        if (target - self.fade_target).abs() >= 0.001 {
            self.fade_start = self.current_volume;
            self.fade_target = target;
            self.fade_started = now;
        }
        self.current_volume = self.fade_value(now);
        Decision {
            state: self.state,
            volume_fraction: self.current_volume,
        }
    }

    pub fn update_config(&mut self, config: &Config, now: Instant) {
        self.config = config.clone();
        self.fade_start = self.current_volume;
        self.fade_target = self.volume_for(self.state);
        self.fade_started = now;
    }

    fn desired_state(&self, signals: Signals) -> State {
        if !signals.game_active {
            State::Max
        } else if signals.game_peak >= self.config.thresholds.quiet_peak
            && signals.input_idle
                >= Duration::from_secs_f32(self.config.timing.cutscene_idle_secs)
        {
            State::Low
        } else if signals.speech_present {
            State::Mid
        } else {
            State::Max
        }
    }

    fn transition_delay(&self, target: State) -> Duration {
        let exit_delay = match self.state {
            State::Low => self.config.timing.exit_low_ms,
            State::Mid => self.config.timing.exit_mid_ms,
            State::Max => 0,
        };
        let enter_delay = match target {
            State::Low => self.config.timing.enter_low_ms,
            State::Mid => self.config.timing.enter_mid_ms,
            State::Max => 0,
        };
        Duration::from_millis(exit_delay.max(enter_delay))
    }

    fn volume_for(&self, state: State) -> f32 {
        match state {
            State::Max => self.config.volume.max / 100.0,
            State::Mid => self.config.volume.mid / 100.0,
            State::Low => self.config.volume.low / 100.0,
        }
    }

    fn fade_value(&self, now: Instant) -> f32 {
        let duration = Duration::from_millis(self.config.timing.fade_ms);
        if duration.is_zero() {
            return self.fade_target;
        }
        let progress = (now.duration_since(self.fade_started).as_secs_f32()
            / duration.as_secs_f32())
        .clamp(0.0, 1.0);
        self.fade_start + (self.fade_target - self.fade_start) * progress
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signals(peak: f32, idle: Duration, speech: bool) -> Signals {
        Signals {
            game_active: true,
            game_peak: peak,
            input_idle: idle,
            speech_present: speech,
        }
    }

    #[test]
    fn quiet_gameplay_stays_max() {
        let config = Config::default();
        let mut controller = Controller::new(&config);
        let decision = controller.update(
            signals(0.0, Duration::from_secs(60), false),
            Instant::now() + Duration::from_secs(10),
        );
        assert_eq!(decision.state, State::Max);
        assert_eq!(decision.volume_fraction, config.volume.max / 100.0);
    }

    #[test]
    fn quiet_dialogue_below_the_threshold_still_counts() {
        let mut config = Config::default();
        config.timing.enter_mid_ms = 0;
        let mut controller = Controller::new(&config);
        let decision = controller.update(signals(0.005, Duration::ZERO, true), Instant::now());
        assert_eq!(decision.state, State::Mid);
    }

    #[test]
    fn no_game_restores_original_even_when_max_is_configured_lower() {
        let mut config = Config::default();
        config.volume.max = 80.0;
        config.timing.fade_ms = 0;
        let mut controller = Controller::new(&config);
        let decision = controller.update(
            Signals {
                game_active: false,
                game_peak: 0.0,
                input_idle: Duration::ZERO,
                speech_present: false,
            },
            Instant::now(),
        );
        assert_eq!(decision.volume_fraction, 1.0);
    }

    #[test]
    fn dialogue_state_requires_hold_and_fades_to_mid_volume() {
        let config = Config::default();
        let mut controller = Controller::new(&config);
        let start = Instant::now();
        let dialogue = signals(0.5, Duration::ZERO, true);
        assert_eq!(controller.update(dialogue, start).state, State::Max);
        assert_eq!(
            controller
                .update(dialogue, start + Duration::from_millis(600))
                .state,
            State::Mid
        );
        let faded = controller.update(dialogue, start + Duration::from_millis(1100));
        assert_eq!(faded.volume_fraction, 0.5);
        assert_eq!(
            controller
                .update(
                    signals(0.5, Duration::ZERO, false),
                    start + Duration::from_millis(1101)
                )
                .state,
            State::Mid
        );
        assert_eq!(
            controller
                .update(
                    signals(0.5, Duration::ZERO, false),
                    start + Duration::from_millis(3100)
                )
                .state,
            State::Mid
        );
        assert_eq!(
            controller
                .update(
                    signals(0.5, Duration::ZERO, false),
                    start + Duration::from_millis(3101)
                )
                .state,
            State::Max
        );
    }

    #[test]
    fn transition_waits_for_the_longer_source_exit_or_target_enter_delay() {
        let mut config = Config::default();
        config.timing.enter_low_ms = 0;
        config.timing.exit_low_ms = 1000;
        config.timing.enter_mid_ms = 5000;
        config.timing.fade_ms = 0;
        let mut controller = Controller::new(&config);
        let start = Instant::now();
        let cutscene = signals(0.5, Duration::from_secs(10), false);
        assert_eq!(controller.update(cutscene, start).state, State::Low);
        let dialogue = signals(0.5, Duration::ZERO, true);
        assert_eq!(
            controller
                .update(dialogue, start + Duration::from_millis(1000))
                .state,
            State::Low
        );
        assert_eq!(
            controller
                .update(dialogue, start + Duration::from_millis(5999))
                .state,
            State::Low
        );
        assert_eq!(
            controller
                .update(dialogue, start + Duration::from_millis(6000))
                .state,
            State::Mid
        );
    }

    #[test]
    fn live_config_update_changes_the_current_state_volume() {
        let mut config = Config::default();
        config.timing.enter_mid_ms = 0;
        config.timing.fade_ms = 0;
        let mut controller = Controller::new(&config);
        let now = Instant::now();
        let dialogue = signals(0.5, Duration::ZERO, true);
        assert_eq!(controller.update(dialogue, now).volume_fraction, 0.5);

        config.volume.mid = 30.0;
        controller.update_config(&config, now + Duration::from_millis(1));
        assert_eq!(
            controller
                .update(dialogue, now + Duration::from_millis(2))
                .volume_fraction,
            0.3
        );
    }

    #[test]
    fn low_requires_enter_delay_and_restores_after_game_closes() {
        let mut config = Config::default();
        config.timing.enter_low_ms = 100;
        config.timing.fade_ms = 0;
        let mut controller = Controller::new(&config);
        let start = Instant::now();
        let active = signals(0.4, Duration::from_secs(10), false);
        assert_eq!(controller.update(active, start).state, State::Max);
        assert_eq!(
            controller
                .update(active, start + Duration::from_millis(100))
                .state,
            State::Low
        );
        assert_eq!(
            controller
                .update(
                    Signals {
                        game_active: false,
                        ..active
                    },
                    start + Duration::from_millis(101)
                )
                .state,
            State::Low
        );
        assert_eq!(
            controller
                .update(
                    Signals {
                        game_active: false,
                        ..active
                    },
                    start + Duration::from_millis(3101)
                )
                .state,
            State::Max
        );
    }
}
