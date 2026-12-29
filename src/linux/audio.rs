//! Scaffold: same API as `src/audio.rs`. See the Linux design doc for the PulseAudio backend.
use std::sync::Arc;

pub struct AudioSession {
    pub process_id: u32,
    pub executable: Arc<str>,
    pub peak: f32,
    pub is_spotify: bool,
    pub is_foreground: bool,
    pub is_fullscreen: bool,
}

pub struct AudioBackend;

impl AudioBackend {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self)
    }

    pub fn set_restore_on_drop(&mut self, _restore: bool) {}

    pub fn refresh_sessions(&mut self, result: &mut Vec<AudioSession>) -> anyhow::Result<()> {
        result.clear();
        anyhow::bail!("Linux audio is not implemented yet")
    }

    pub fn volume(&self, _session: &AudioSession) -> anyhow::Result<f32> {
        anyhow::bail!("Linux audio is not implemented yet")
    }

    pub fn original_volume(&mut self, _session: &AudioSession) -> anyhow::Result<f32> {
        anyhow::bail!("Linux audio is not implemented yet")
    }

    pub fn set_volume(&mut self, _session: &AudioSession, _volume: f32) -> anyhow::Result<()> {
        anyhow::bail!("Linux audio is not implemented yet")
    }

    pub fn release(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    pub fn restore_original_volumes(&self) -> anyhow::Result<()> {
        Ok(())
    }
}
