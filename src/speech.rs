use crate::config::SpeechEngine;
use anyhow::{Context, bail};
use std::time::{Duration, Instant};
use silero_vad_crs::SileroVad;
use wasapi::{AudioCaptureClient, AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use webrtc_vad::{SampleRate, Vad, VadMode};

const SAMPLE_RATE: usize = 16_000;
const WEBRTC_FRAME: usize = 160;
const SILERO_FRAME: usize = 512;

struct ProcessCapture {
    _client: AudioClient,
    capture: AudioCaptureClient,
}

/// Boosts quiet game audio so a low in-game dialogue slider needs no calibration.
#[derive(Default)]
struct AutoGain {
    envelope: f32,
}

impl AutoGain {
    fn apply(&mut self, frame: &mut [f32]) {
        let peak = frame.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        // Loudest recent level, halving every 2 s.
        let decay = 0.5_f32.powf(frame.len() as f32 / (2 * SAMPLE_RATE) as f32);
        self.envelope = peak.max(self.envelope * decay);
        // shortcut: gain capped at 40x, so hiss in near-silence stays quiet; raise if dialogue is quieter.
        let gain = (0.5 / self.envelope.max(f32::EPSILON)).clamp(1.0, 40.0);
        for sample in frame {
            *sample = (*sample * gain).clamp(-1.0, 1.0);
        }
    }
}

/// Turns 16 kHz mono samples into "someone is talking".
struct Listener {
    engine: SpeechEngine,
    webrtc: Vad,
    silero: SileroVad,
    gain: AutoGain,
    frame: Vec<f32>,
    last_speech: Option<Instant>,
    voiced_history: u32,
    voiced_streak: u32,
}

impl Listener {
    fn new() -> Self {
        Self {
            engine: SpeechEngine::default(),
            webrtc: Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::VeryAggressive),
            silero: SileroVad::new().expect("load the embedded Silero model"),
            gain: AutoGain::default(),
            frame: Vec::with_capacity(SILERO_FRAME),
            last_speech: None,
            voiced_history: 0,
            voiced_streak: 0,
        }
    }

    fn reset(&mut self) {
        self.silero.reset();
        self.gain = AutoGain::default();
        self.frame.clear();
        self.last_speech = None;
        self.voiced_history = 0;
        self.voiced_streak = 0;
    }

    fn push(&mut self, sample: f32) -> anyhow::Result<()> {
        self.frame.push(sample);
        let size = match self.engine {
            SpeechEngine::Silero => SILERO_FRAME,
            SpeechEngine::Webrtc => WEBRTC_FRAME,
        };
        if self.frame.len() < size {
            return Ok(());
        }
        self.gain.apply(&mut self.frame);
        let recent = self
            .last_speech
            .is_some_and(|last| last.elapsed() <= Duration::from_secs(6));
        let speaking = match self.engine {
            SpeechEngine::Silero => {
                let probability = self.silero.forward_chunk(&self.frame)?;
                sustained_probability(&mut self.voiced_streak, probability, recent)
            }
            SpeechEngine::Webrtc => {
                let mut pcm = [0_i16; WEBRTC_FRAME];
                for (out, sample) in pcm.iter_mut().zip(&self.frame) {
                    *out = (sample * i16::MAX as f32) as i16;
                }
                let voiced = self
                    .webrtc
                    .is_voice_segment(&pcm)
                    .map_err(|_| anyhow::anyhow!("WebRTC VAD rejected an audio frame"))?;
                sustained_voice(&mut self.voiced_history, voiced, recent)
            }
        };
        if speaking {
            self.last_speech = Some(Instant::now());
        }
        self.frame.clear();
        Ok(())
    }

    fn speaking(&self) -> bool {
        self.last_speech
            .is_some_and(|last| last.elapsed() <= Duration::from_millis(500))
    }
}

pub struct SpeechDetector {
    listener: Listener,
    capture: Option<(u32, ProcessCapture)>,
    buffer: Vec<u8>,
    retry_after: Option<(u32, Instant)>,
}

impl SpeechDetector {
    pub fn new() -> Self {
        Self {
            listener: Listener::new(),
            capture: None,
            buffer: vec![0_u8; SAMPLE_RATE * 2 * std::mem::size_of::<f32>()],
            retry_after: None,
        }
    }

    pub fn detect(&mut self, process_id: u32, engine: SpeechEngine) -> anyhow::Result<bool> {
        if self.listener.engine != engine {
            self.listener.engine = engine;
            self.listener.reset();
        }
        if self.capture.as_ref().map(|(pid, _)| *pid) != Some(process_id) {
            self.capture = None;
            self.listener.reset();
            if let Some((retry_pid, until)) = self.retry_after {
                if retry_pid == process_id && Instant::now() < until {
                    bail!("process loopback activation is in a retry backoff");
                }
                if retry_pid != process_id {
                    self.retry_after = None;
                }
            }
            match open_process_capture(process_id) {
                Ok(capture) => {
                    self.capture = Some((process_id, capture));
                    self.retry_after = None;
                }
                Err(error) => {
                    self.retry_after = Some((process_id, Instant::now() + Duration::from_secs(2)));
                    return Err(error);
                }
            }
        }

        let (_, stream) = self.capture.as_mut().expect("capture initialized above");
        loop {
            let Some(packet_size) = stream
                .capture
                .get_next_packet_size()
                .context("query process loopback packet size")?
            else {
                break;
            };
            if packet_size == 0 {
                break;
            }
            let (frames_read, _) = stream
                .capture
                .read_from_device(&mut self.buffer)
                .context("read process loopback audio")?;
            for sample in self.buffer[..frames_read as usize * 8].chunks_exact(8) {
                let left = f32::from_le_bytes(sample[0..4].try_into().expect("4-byte sample"));
                let right = f32::from_le_bytes(sample[4..8].try_into().expect("4-byte sample"));
                self.listener.push((left + right) * 0.5)?;
            }
        }
        Ok(self.listener.speaking())
    }

    pub fn stop(&mut self) {
        self.capture = None;
        self.listener.reset();
        self.retry_after = None;
    }
}

/// Shifts one 10 ms VAD verdict into `history`; true when 20 of the last 30 are voiced,
/// so short noise hits (footsteps, landings, rain spikes) do not count as talking.
/// Mid-conversation 12 are enough, so the next speaker's reply is not taken for gameplay.
fn sustained_voice(history: &mut u32, voiced: bool, recent: bool) -> bool {
    *history = ((*history << 1) | u32::from(voiced)) & ((1 << 30) - 1);
    history.count_ones() >= if recent { 12 } else { 20 }
}

/// Silero scores 32 ms frames. Four in a row (128 ms) start talking, so UI blips do not;
/// mid-conversation two softer ones are enough.
fn sustained_probability(streak: &mut u32, probability: f32, recent: bool) -> bool {
    let (threshold, needed) = if recent { (0.35, 2) } else { (0.5, 4) };
    *streak = if probability >= threshold { *streak + 1 } else { 0 };
    *streak >= needed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scattered_noise_hits_are_not_speech() {
        let mut history = 0;
        assert!((0..300).all(|frame| !sustained_voice(&mut history, frame % 4 == 0, false)));
    }

    #[test]
    fn continuous_voice_is_speech() {
        let mut history = 0;
        let heard: Vec<_> = (0..30).map(|_| sustained_voice(&mut history, true, false)).collect();
        assert!(!heard[18] && heard[19] && heard[29]);
    }

    #[test]
    fn broken_up_reply_counts_only_mid_conversation() {
        let (mut cold, mut warm) = (0, 0);
        for frame in 0..60 {
            let voiced = frame % 2 == 0;
            assert!(!sustained_voice(&mut cold, voiced, false));
            assert_eq!(sustained_voice(&mut warm, voiced, true), frame >= 22);
        }
    }

    #[test]
    fn short_blip_does_not_start_talking() {
        let mut streak = 0;
        let heard = [0.9, 0.9, 0.9, 0.1, 0.9].map(|p| sustained_probability(&mut streak, p, false));
        assert_eq!(heard, [false; 5]);
    }

    #[test]
    fn softer_reply_counts_only_mid_conversation() {
        let (mut cold, mut warm) = (0, 0);
        assert!((0..10).all(|_| !sustained_probability(&mut cold, 0.4, false)));
        assert!(!sustained_probability(&mut warm, 0.4, true));
        assert!(sustained_probability(&mut warm, 0.4, true));
    }

    #[test]
    fn auto_gain_boosts_quiet_audio_and_leaves_loud_alone() {
        let mut quiet = [0.02_f32; SILERO_FRAME];
        AutoGain::default().apply(&mut quiet);
        assert!((quiet[0] - 0.5).abs() < 0.001);
        let mut loud = [0.8_f32; SILERO_FRAME];
        AutoGain::default().apply(&mut loud);
        assert_eq!(loud[0], 0.8);
    }

    /// Runs the bundled model, so a broken native build fails here and not in the app.
    #[test]
    fn silero_ignores_silence_and_beeps() {
        let mut listener = Listener::new();
        for index in 0..SAMPLE_RATE * 2 {
            let beep = index % 8000 < 1600 && index >= SAMPLE_RATE;
            let tone = (index as f32 * 2000.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin();
            listener.push(if beep { tone * 0.3 } else { 0.0 }).unwrap();
            assert!(!listener.speaking());
        }
    }
}

fn open_process_capture(process_id: u32) -> anyhow::Result<ProcessCapture> {
    let mut client = AudioClient::new_application_loopback_client(process_id, true)
        .join()
        .context("activate process loopback")?;
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE, 2, None);
    client
        .initialize_client(
            &format,
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 200_000,
            },
            None,
        )
        .context("initialize process loopback stream")?;
    client
        .start_stream()
        .context("start process loopback stream")?;
    let capture = client
        .get_audiocaptureclient()
        .context("get process loopback capture client")?;
    Ok(ProcessCapture {
        _client: client,
        capture,
    })
}
