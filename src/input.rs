use anyhow::Context;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

#[derive(Clone, Copy, Default)]
struct PadSnapshot {
    buttons: u16,
    left_x: i16,
    left_y: i16,
    right_x: i16,
    right_y: i16,
    left_trigger: u8,
    right_trigger: u8,
}

#[derive(Default)]
pub struct InputTracker {
    system_idle: Duration,
    last_gamepad_input: Option<Instant>,
    pads: [Option<PadSnapshot>; 4],
}

impl InputTracker {
    pub fn idle_for(&self) -> Duration {
        self.last_gamepad_input
            .map(|last| self.system_idle.min(last.elapsed()))
            .unwrap_or(self.system_idle)
    }
}

pub fn spawn(
    tracker: Arc<Mutex<InputTracker>>,
    running: Arc<AtomicBool>,
    deadzone: Arc<AtomicU32>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut last_warning = None;
        while running.load(Ordering::Acquire) {
            match tracker.lock() {
                Ok(mut tracker) => {
                    if let Err(error) =
                        tracker.poll(f32::from_bits(deadzone.load(Ordering::Relaxed)))
                    {
                        if last_warning
                            .is_none_or(|last: Instant| last.elapsed() >= Duration::from_secs(5))
                        {
                            tracing::warn!("could not read keyboard/mouse idle time: {error:#}");
                            last_warning = Some(Instant::now());
                        }
                    }
                }
                Err(error) => {
                    if last_warning
                        .is_none_or(|last: Instant| last.elapsed() >= Duration::from_secs(5))
                    {
                        tracing::error!("input tracker lock poisoned: {error}");
                        last_warning = Some(Instant::now());
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
    })
}

impl InputTracker {
    fn poll(&mut self, deadzone: f32) -> anyhow::Result<()> {
        self.system_idle = system_idle_time()?;
        let now = Instant::now();
        for slot in 0..4 {
            let mut state = XINPUT_STATE::default();
            let result = unsafe { XInputGetState(slot, &mut state) };
            if result != 0 {
                self.pads[slot as usize] = None;
                continue;
            }
            let current = PadSnapshot::from(state);
            let active = match self.pads[slot as usize] {
                Some(previous) => current.has_activity_from(previous, deadzone),
                None => current.has_active_input(deadzone),
            };
            if active {
                self.last_gamepad_input = Some(now);
            }
            self.pads[slot as usize] = Some(current);
        }
        Ok(())
    }
}

impl From<XINPUT_STATE> for PadSnapshot {
    fn from(state: XINPUT_STATE) -> Self {
        Self {
            buttons: state.Gamepad.wButtons.0,
            left_x: state.Gamepad.sThumbLX,
            left_y: state.Gamepad.sThumbLY,
            right_x: state.Gamepad.sThumbRX,
            right_y: state.Gamepad.sThumbRY,
            left_trigger: state.Gamepad.bLeftTrigger,
            right_trigger: state.Gamepad.bRightTrigger,
        }
    }
}

impl PadSnapshot {
    fn has_activity_from(self, previous: Self, deadzone: f32) -> bool {
        if self.buttons != previous.buttons
            || self.left_trigger != previous.left_trigger
            || self.right_trigger != previous.right_trigger
        {
            return true;
        }
        self.has_active_input(deadzone)
    }

    fn has_active_input(self, deadzone: f32) -> bool {
        let threshold = (deadzone.clamp(0.0, 1.0) * i16::MAX as f32) as i16;
        [self.left_x, self.left_y, self.right_x, self.right_y]
            .iter()
            .any(|value| i32::from(*value).abs() > i32::from(threshold))
    }
}

fn system_idle_time() -> anyhow::Result<Duration> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return Err(anyhow::anyhow!("GetLastInputInfo returned FALSE"))
            .context("read keyboard/mouse idle time");
    }
    let elapsed_ms = unsafe { GetTickCount() }.wrapping_sub(info.dwTime);
    Ok(Duration::from_millis(elapsed_ms as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_does_not_count_small_stick_deflection() {
        let previous = PadSnapshot::default();
        let current = PadSnapshot {
            left_x: 3000,
            ..previous
        };
        assert!(!current.has_activity_from(previous, 0.15));
        assert!(current.has_activity_from(previous, 0.05));
    }
}
