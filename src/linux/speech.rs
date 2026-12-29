//! Scaffold: speech detection needs the Linux audio backend first.
use crate::config::SpeechEngine;

pub struct SpeechDetector;

impl SpeechDetector {
    pub fn new() -> Self {
        Self
    }

    pub fn detect(&mut self, _process_id: u32, _engine: SpeechEngine) -> anyhow::Result<bool> {
        anyhow::bail!("Linux speech detection is not implemented yet")
    }

    pub fn stop(&mut self) {}
}
