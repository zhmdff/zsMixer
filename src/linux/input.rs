//! Scaffold: no idle or gamepad detection yet, so the user always counts as active.
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Default)]
pub struct InputTracker;

impl InputTracker {
    pub fn idle_for(&self) -> Duration {
        Duration::ZERO
    }
}

pub fn spawn(
    _tracker: Arc<Mutex<InputTracker>>,
    _running: Arc<AtomicBool>,
    _deadzone: Arc<AtomicU32>,
) -> JoinHandle<()> {
    thread::spawn(|| {})
}
