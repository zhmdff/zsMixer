use anyhow::Context;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
};
use windows_core::Interface;

pub struct AudioSession {
    pub process_id: u32,
    pub executable: Arc<str>,
    pub peak: f32,
    pub is_spotify: bool,
    pub is_foreground: bool,
    pub is_fullscreen: bool,
    session_key: String,
    volume: ISimpleAudioVolume,
}

pub struct AudioBackend {
    enumerator: Option<IMMDeviceEnumerator>,
    original_volumes: HashMap<String, (ISimpleAudioVolume, f32)>,
    last_applied_volumes: HashMap<String, f32>,
    process_names: HashMap<u32, Arc<str>>,
    parent_processes: HashMap<u32, u32>,
    peak_smoothers: HashMap<u32, PeakSmoother>,
    active_processes: HashSet<u32>,
    process_snapshot_at: Option<Instant>,
    com_initialized: bool,
    restore_on_drop: bool,
}

#[derive(Default)]
struct PeakSmoother {
    samples: [f32; 5],
    count: usize,
    next: usize,
    sum: f32,
}

impl PeakSmoother {
    fn push(&mut self, value: f32) -> f32 {
        if self.count == self.samples.len() {
            self.sum -= self.samples[self.next];
        } else {
            self.count += 1;
        }
        self.samples[self.next] = value;
        self.sum += value;
        self.next = (self.next + 1) % self.samples.len();
        self.sum / self.count as f32
    }
}

impl AudioBackend {
    pub fn new() -> anyhow::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .context("initialize COM apartment")?;
        }
        let enumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(enumerator) => enumerator,
            Err(error) => {
                unsafe { CoUninitialize() };
                return Err(error).context("create Core Audio device enumerator");
            }
        };
        Ok(Self {
            enumerator: Some(enumerator),
            original_volumes: HashMap::new(),
            last_applied_volumes: HashMap::new(),
            process_names: HashMap::new(),
            parent_processes: HashMap::new(),
            peak_smoothers: HashMap::new(),
            active_processes: HashSet::new(),
            process_snapshot_at: None,
            com_initialized: true,
            restore_on_drop: true,
        })
    }

    pub fn set_restore_on_drop(&mut self, restore: bool) {
        self.restore_on_drop = restore;
    }

    pub fn refresh_sessions(&mut self, result: &mut Vec<AudioSession>) -> anyhow::Result<()> {
        result.clear();
        self.active_processes.clear();
        if self
            .process_snapshot_at
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(2))
        {
            self.refresh_processes()?;
        }
        let enumerator = self
            .enumerator
            .as_ref()
            .context("Core Audio device enumerator is unavailable")?;
        let device = unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .context("get default render device")?
        };
        let manager: IAudioSessionManager2 = unsafe {
            device
                .Activate(CLSCTX_ALL, None)
                .context("activate audio session manager")?
        };
        let sessions = unsafe {
            manager
                .GetSessionEnumerator()
                .context("enumerate audio sessions")?
        };
        let count = unsafe { sessions.GetCount() }.context("get audio session count")?;
        let foreground = foreground_window();
        let foreground_pid = foreground.and_then(window_process_id);
        for index in 0..count {
            let session = match unsafe { sessions.GetSession(index) } {
                Ok(session) => session,
                Err(error) => {
                    tracing::debug!(index, %error, "skip unavailable audio session");
                    continue;
                }
            };
            let control: IAudioSessionControl2 = match session.cast() {
                Ok(control) => control,
                Err(error) => {
                    tracing::debug!(index, %error, "skip session without session control 2");
                    continue;
                }
            };
            if unsafe { control.GetState() }.ok() != Some(AudioSessionStateActive) {
                continue;
            }
            let process_id = match unsafe { control.GetProcessId() } {
                Ok(process_id) if process_id != 0 => process_id,
                _ => continue,
            };
            let executable = self
                .process_names
                .get(&process_id)
                .cloned()
                .unwrap_or_else(|| Arc::from(""));
            let meter: IAudioMeterInformation = match control.cast() {
                Ok(meter) => meter,
                Err(error) => {
                    tracing::debug!(process_id, %error, "session meter unavailable");
                    continue;
                }
            };
            let volume: ISimpleAudioVolume = match control.cast() {
                Ok(volume) => volume,
                Err(error) => {
                    tracing::debug!(process_id, %error, "session volume unavailable");
                    continue;
                }
            };
            let session_key = match unsafe { control.GetSessionInstanceIdentifier() } {
                Ok(identifier) => {
                    let value = unsafe { identifier.to_string() };
                    unsafe { CoTaskMemFree(Some(identifier.0.cast())) };
                    value.context("decode audio session identifier")?
                }
                Err(error) => {
                    tracing::debug!(process_id, %error, "audio session identifier unavailable");
                    format!("{process_id}:{index}")
                }
            };
            let is_spotify = executable.eq_ignore_ascii_case("spotify.exe")
                || self.is_spotify_descendant(process_id);
            let raw_peak = match unsafe { meter.GetPeakValue() } {
                Ok(peak) => peak.clamp(0.0, 1.0),
                Err(error) => {
                    tracing::debug!(process_id, %error, "session peak meter read failed");
                    continue;
                }
            };
            self.active_processes.insert(process_id);
            let peak = self
                .peak_smoothers
                .entry(process_id)
                .or_default()
                .push(raw_peak);
            let is_foreground = foreground_pid == Some(process_id);
            result.push(AudioSession {
                process_id,
                executable,
                peak,
                is_spotify,
                is_foreground,
                is_fullscreen: is_foreground && foreground.is_some_and(window_is_fullscreen),
                session_key,
                volume,
            });
        }
        let active_processes = &self.active_processes;
        self.peak_smoothers
            .retain(|process_id, _| active_processes.contains(process_id));
        Ok(())
    }

    pub fn volume(&self, session: &AudioSession) -> anyhow::Result<f32> {
        unsafe { session.volume.GetMasterVolume() }.context("read session volume")
    }

    pub fn original_volume(&mut self, session: &AudioSession) -> anyhow::Result<f32> {
        if let Some((_, volume)) = self.original_volumes.get(&session.session_key) {
            return Ok(*volume);
        }
        let volume =
            unsafe { session.volume.GetMasterVolume() }.context("read Spotify session volume")?;
        self.original_volumes.insert(
            session.session_key.clone(),
            (session.volume.clone(), volume),
        );
        Ok(volume)
    }

    pub fn set_volume(&mut self, session: &AudioSession, volume: f32) -> anyhow::Result<()> {
        let volume = volume.clamp(0.0, 1.0);
        if self
            .last_applied_volumes
            .get(&session.session_key)
            .is_some_and(|last| (last - volume).abs() < 0.001)
        {
            return Ok(());
        }
        unsafe {
            session
                .volume
                .SetMasterVolume(volume, &windows_core::GUID::zeroed())
                .context("set Spotify session volume")?;
        }
        self.last_applied_volumes
            .insert(session.session_key.clone(), volume);
        Ok(())
    }

    /// Restores Spotify once and forgets the baselines, so the next read is fresh.
    /// A vanished session is not retried.
    pub fn release(&mut self) -> anyhow::Result<()> {
        self.last_applied_volumes.clear();
        restore_and_forget(&mut self.original_volumes, |(volume, original)| {
            unsafe { volume.SetMasterVolume(*original, &windows_core::GUID::zeroed()) }
                .context("restore Spotify session volume")
        })
    }

    pub fn restore_original_volumes(&self) -> anyhow::Result<()> {
        let mut failures = Vec::new();
        for (session_key, (volume, original)) in &self.original_volumes {
            if let Err(error) =
                unsafe { volume.SetMasterVolume(*original, &windows_core::GUID::zeroed()) }
            {
                failures.push(format!("{session_key}: {error}"));
            }
        }
        if !failures.is_empty() {
            anyhow::bail!(
                "could not restore all Spotify sessions: {}",
                failures.join("; ")
            );
        }
        Ok(())
    }

    fn refresh_processes(&mut self) -> anyhow::Result<()> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .context("snapshot Windows processes")?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut processes = Vec::new();
        if let Err(error) = unsafe { Process32FirstW(snapshot, &mut entry) } {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(snapshot) };
            return Err(error).context("read first process from Windows snapshot");
        }
        loop {
            let name = String::from_utf16_lossy(
                &entry.szExeFile[..entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len())],
            );
            processes.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                break;
            }
        }
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(snapshot) };
        self.process_names = processes
            .iter()
            .map(|(pid, _, name)| (*pid, Arc::<str>::from(name.as_str())))
            .collect();
        self.parent_processes = processes
            .into_iter()
            .map(|(pid, parent, _)| (pid, parent))
            .collect();
        self.process_snapshot_at = Some(Instant::now());
        Ok(())
    }

    fn is_spotify_descendant(&self, process_id: u32) -> bool {
        let mut current = process_id;
        for _ in 0..32 {
            let Some(name) = self.process_names.get(&current) else {
                return false;
            };
            if name.eq_ignore_ascii_case("spotify.exe") {
                return true;
            }
            let Some(parent) = self.parent_processes.get(&current) else {
                return false;
            };
            if *parent == current {
                return false;
            }
            current = *parent;
        }
        false
    }
}

impl Drop for AudioBackend {
    fn drop(&mut self) {
        if self.restore_on_drop {
            if let Err(error) = self.restore_original_volumes() {
                tracing::error!("failed to restore Spotify volume during shutdown: {error:#}");
            }
        }
        self.original_volumes.clear();
        self.enumerator.take();
        if self.com_initialized {
            unsafe { CoUninitialize() };
        }
    }
}

fn foreground_window() -> Option<windows::Win32::Foundation::HWND> {
    let window = unsafe { GetForegroundWindow() };
    (!window.0.is_null()).then_some(window)
}

fn window_process_id(window: windows::Win32::Foundation::HWND) -> Option<u32> {
    let mut process_id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
    (process_id != 0).then_some(process_id)
}

fn window_is_fullscreen(window: windows::Win32::Foundation::HWND) -> bool {
    let mut rect = windows::Win32::Foundation::RECT::default();
    if unsafe { GetWindowRect(window, &mut rect) }.is_err() {
        return false;
    }
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return false;
    }
    rect.left <= info.rcMonitor.left + 2
        && rect.top <= info.rcMonitor.top + 2
        && rect.right >= info.rcMonitor.right - 2
        && rect.bottom >= info.rcMonitor.bottom - 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_smoothing_dampens_a_single_spike() {
        let mut smoother = PeakSmoother::default();
        assert_eq!(smoother.push(0.0), 0.0);
        assert_eq!(smoother.push(1.0), 0.5);
        assert_eq!(smoother.push(0.0), 1.0 / 3.0);
    }
}

fn restore_and_forget<K, V>(
    saved: &mut HashMap<K, V>,
    restore: impl Fn(&V) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut result = Ok(());
    for (_, value) in saved.drain() {
        if let Err(error) = restore(&value) {
            result = Err(error);
        }
    }
    result
}

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn release_forgets_sessions_even_when_restore_fails() {
        let mut saved = HashMap::from([("gone", false), ("live", true)]);
        let restore = |ok: &bool| ok.then_some(()).context("session is gone");
        assert!(restore_and_forget(&mut saved, restore).is_err());
        assert!(saved.is_empty());
    }
}
