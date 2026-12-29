use anyhow::{Context, bail};
use std::time::{Duration, Instant};
use wasapi::{AudioCaptureClient, AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use webrtc_vad::{SampleRate, Vad, VadMode};

struct ProcessCapture {
    _client: AudioClient,
    capture: AudioCaptureClient,
}

pub struct WebRtcDetector {
    vad: Vad,
    capture: Option<(u32, ProcessCapture)>,
    frame: Vec<i16>,
    buffer: Vec<u8>,
    last_speech: Option<Instant>,
    voiced_history: u32,
    retry_after: Option<(u32, Instant)>,
}

impl WebRtcDetector {
    pub fn new() -> Self {
        Self {
            vad: Vad::new_with_rate_and_mode(SampleRate::Rate48kHz, VadMode::VeryAggressive),
            capture: None,
            frame: Vec::with_capacity(480),
            buffer: vec![0_u8; 48_000 * 2 * std::mem::size_of::<f32>() / 10],
            last_speech: None,
            voiced_history: 0,
            retry_after: None,
        }
    }

    pub fn detect(&mut self, process_id: u32) -> anyhow::Result<bool> {
        if self.capture.as_ref().map(|(pid, _)| *pid) != Some(process_id) {
            self.capture = None;
            self.frame.clear();
            self.last_speech = None;
            self.voiced_history = 0;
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
                let mono = ((left + right) * 0.5 * i16::MAX as f32)
                    .clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                self.frame.push(mono);
                if self.frame.len() == 480 {
                    let voiced = self
                        .vad
                        .is_voice_segment(&self.frame)
                        .map_err(|_| anyhow::anyhow!("WebRTC VAD rejected an audio frame"))?;
                    let recent = self
                        .last_speech
                        .is_some_and(|last| last.elapsed() <= Duration::from_secs(6));
                    if sustained_voice(&mut self.voiced_history, voiced, recent) {
                        self.last_speech = Some(Instant::now());
                    }
                    self.frame.clear();
                }
            }
        }
        Ok(self
            .last_speech
            .is_some_and(|last| last.elapsed() <= Duration::from_millis(500)))
    }

    pub fn stop(&mut self) {
        self.capture = None;
        self.frame.clear();
        self.last_speech = None;
        self.voiced_history = 0;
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

#[cfg(test)]
mod tests {
    use super::sustained_voice;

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
}

fn open_process_capture(process_id: u32) -> anyhow::Result<ProcessCapture> {
    let mut client = AudioClient::new_application_loopback_client(process_id, true)
        .join()
        .context("activate process loopback")?;
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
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
