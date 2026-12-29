//! Scaffold: speech detection needs the Linux audio backend first.
pub struct WebRtcDetector;

impl WebRtcDetector {
    pub fn new() -> Self {
        Self
    }

    pub fn detect(&mut self, _process_id: u32) -> anyhow::Result<bool> {
        anyhow::bail!("Linux speech detection is not implemented yet")
    }

    pub fn stop(&mut self) {}
}
