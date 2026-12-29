use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub volume: VolumeConfig,
    pub thresholds: ThresholdConfig,
    pub timing: TimingConfig,
    pub input: InputConfig,
    pub games: GameConfig,
    pub app: AppConfig,
    pub speech: SpeechConfig,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechEngine {
    #[default]
    Silero,
    Webrtc,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SpeechConfig {
    pub engine: SpeechEngine,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct AppConfig {
    pub restore_on_exit: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct VolumeConfig {
    pub max: f32,
    pub mid: f32,
    pub low: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct ThresholdConfig {
    pub quiet_peak: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct TimingConfig {
    pub cutscene_idle_secs: f32,
    pub enter_low_ms: u64,
    pub exit_low_ms: u64,
    pub enter_mid_ms: u64,
    pub exit_mid_ms: u64,
    pub fade_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct InputConfig {
    pub gamepad_deadzone: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct GameConfig {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

impl Default for VolumeConfig {
    fn default() -> Self {
        Self {
            max: 100.0,
            mid: 50.0,
            low: 20.0,
        }
    }
}

impl Default for ThresholdConfig {
    fn default() -> Self {
        Self { quiet_peak: 0.02 }
    }
}

impl Default for TimingConfig {
    fn default() -> Self {
        Self {
            cutscene_idle_secs: 8.0,
            enter_low_ms: 1500,
            exit_low_ms: 3000,
            enter_mid_ms: 600,
            exit_mid_ms: 2000,
            fade_ms: 500,
        }
    }
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            gamepad_deadzone: 0.15,
        }
    }
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            include: Vec::new(),
            exclude: [
                "spotify.exe",
                "discord.exe",
                "chrome.exe",
                "msedge.exe",
                "firefox.exe",
                "explorer.exe",
                "svchost.exe",
                "dwm.exe",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            restore_on_exit: true,
            enabled: true,
        }
    }
}

impl Config {
    pub fn load() -> anyhow::Result<Self> {
        let path = config_path()?;
        if !path.exists() {
            let config = Self::default();
            config.save()?;
            return Ok(config);
        }

        let text =
            fs::read_to_string(&path).with_context(|| format!("read config {}", path.display()))?;
        let config: Self =
            toml::from_str(&text).with_context(|| format!("parse config {}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.validate()?;
        let path = config_path()?;
        fs::create_dir_all(path.parent().context("config path has no parent")?)
            .with_context(|| format!("create config directory for {}", path.display()))?;
        fs::write(&path, toml::to_string_pretty(self)?)
            .with_context(|| format!("write config {}", path.display()))
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        for (name, value) in [
            ("volume.max", self.volume.max),
            ("volume.mid", self.volume.mid),
            ("volume.low", self.volume.low),
        ] {
            if !value.is_finite() || !(0.0..=100.0).contains(&value) {
                bail!("{name} must be a finite percentage between 0 and 100");
            }
        }
        if !self.thresholds.quiet_peak.is_finite()
            || !(0.0..=1.0).contains(&self.thresholds.quiet_peak)
        {
            bail!("thresholds.quiet_peak must be between 0 and 1");
        }
        if !self.timing.cutscene_idle_secs.is_finite()
            || !(0.0..=u32::MAX as f32).contains(&self.timing.cutscene_idle_secs)
        {
            bail!(
                "timing.cutscene_idle_secs must be between 0 and {} seconds",
                u32::MAX
            );
        }
        if !self.input.gamepad_deadzone.is_finite()
            || !(0.0..=1.0).contains(&self.input.gamepad_deadzone)
        {
            bail!("input.gamepad_deadzone must be between 0 and 1");
        }
        Ok(())
    }
}

fn config_path() -> anyhow::Result<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .context("APPDATA is not available")?;
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .context("neither XDG_CONFIG_HOME nor HOME is set")?;
    Ok(root.join("zsMixer").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_match_design_document() {
        let config = Config::default();
        assert_eq!(config.volume.max, 100.0);
        assert_eq!(config.volume.mid, 50.0);
        assert_eq!(config.thresholds.quiet_peak, 0.02);
        assert_eq!(config.timing.cutscene_idle_secs, 8.0);
        assert!(
            config
                .games
                .exclude
                .iter()
                .any(|name| name == "spotify.exe")
        );
    }

    #[test]
    fn enabled_defaults_to_true() {
        let config: Config = toml::from_str("[app]\nrestore_on_exit = false").unwrap();
        assert!(config.app.enabled);
        assert_eq!(config.speech.engine, SpeechEngine::Silero);
    }

    #[test]
    fn rejects_volume_outside_range() {
        let mut config = Config::default();
        config.volume.low = 120.0;
        assert!(config.validate().is_err());
    }

    #[test]
    fn example_config_parses_and_validates() {
        let config: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        assert!(config.validate().is_ok());
        assert!(config.app.restore_on_exit);
    }
}
