//! WASAPI: what this computer plays (loopback), playing a PCM stream, and the outputs' volume.
//! PCM is 16-bit little-endian; Windows converts from and to the device's own format.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Once};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE,
    IAudioCaptureClient, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    WAVE_FORMAT_PCM, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, CoIncrementMTAUsage, CoTaskMemFree, STGM_READ,
};
use windows::core::{HSTRING, Result};

/// COM for every thread of this process, whichever one a call comes from.
fn com() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: no arguments; the reference is kept for the life of the process.
        if let Err(e) = unsafe { CoIncrementMTAUsage() } {
            eprintln!("COM: {e}");
        }
    });
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    com();
    // SAFETY: a standard system class.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn default_output() -> Result<IMMDevice> {
    // SAFETY: a plain COM call.
    unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole) }
}

fn output(id: &str) -> Result<IMMDevice> {
    // SAFETY: the string lives through the call.
    unsafe { enumerator()?.GetDevice(&HSTRING::from(id)) }
}

fn id_of(d: &IMMDevice) -> Result<String> {
    // SAFETY: GetId returns a string the caller frees, which happens after it is copied.
    unsafe {
        let p = d.GetId()?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(s)
    }
}

fn volume_of(d: &IMMDevice) -> Result<IAudioEndpointVolume> {
    // SAFETY: a plain COM call.
    unsafe { d.Activate(CLSCTX_ALL, None) }
}

/// An output of this computer; `volume` is 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub default: bool,
}

pub fn outputs() -> std::result::Result<Vec<Output>, String> {
    let list = || -> Result<Vec<Output>> {
        let default = default_output().and_then(|d| id_of(&d)).unwrap_or_default();
        let mut out = Vec::new();
        // SAFETY: plain COM calls on objects that live through them.
        unsafe {
            let all = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let d = all.Item(i)?;
                let (id, vol) = (id_of(&d)?, volume_of(&d)?);
                let name =
                    d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
                out.push(Output {
                    default: id == default,
                    name: if name.is_empty() { id.clone() } else { name },
                    id,
                    volume: vol.GetMasterVolumeLevelScalar()?,
                    muted: vol.GetMute()?.as_bool(),
                });
            }
        }
        Ok(out)
    };
    list().map_err(|e| e.to_string())
}

pub fn set_volume(id: &str, volume: f32) -> std::result::Result<(), String> {
    // SAFETY: plain COM calls; no event context.
    output(id)
        .and_then(|d| unsafe {
            volume_of(&d)?.SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), std::ptr::null())
        })
        .map_err(|e| e.to_string())
}

pub fn set_muted(id: &str, muted: bool) -> std::result::Result<(), String> {
    // SAFETY: plain COM calls; no event context.
    output(id)
        .and_then(|d| unsafe { volume_of(&d)?.SetMute(muted, std::ptr::null()) })
        .map_err(|e| e.to_string())
}

fn pcm(rate: u32, channels: u16) -> WAVEFORMATEX {
    let align = channels * 2;
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: channels,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * u32::from(align),
        nBlockAlign: align,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

/// A shared-mode stream on [d] in our PCM format, with `ms` of buffer.
fn client(d: &IMMDevice, flags: u32, ms: i64, format: &WAVEFORMATEX) -> Result<IAudioClient> {
    let flags = flags | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: `format` lives through the call.
    unsafe {
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, ms * 10_000, 0, format, None)?;
        Ok(c)
    }
}

/// Remembers the output silenced while its sound plays elsewhere, in case Knit is killed then.
fn mute_note() -> PathBuf {
    std::env::temp_dir().join("knit-muted-output.txt")
}

/// Unmutes the output a killed Knit left muted.
pub fn restore() {
    if let Ok(id) = std::fs::read_to_string(mute_note()) {
        let _ = set_muted(id.trim(), false);
        let _ = std::fs::remove_file(mute_note());
    }
}

/// Silences an output until dropped, unless it was muted already.
struct Muted;

impl Muted {
    fn new(d: &IMMDevice) -> std::result::Result<Option<Muted>, String> {
        let id = id_of(d).map_err(|e| e.to_string())?;
        // SAFETY: a plain COM call.
        if unsafe { volume_of(d).and_then(|v| v.GetMute()) }.map_err(|e| e.to_string())?.as_bool() {
            return Ok(None);
        }
        std::fs::write(mute_note(), &id).map_err(|e| e.to_string())?;
        let guard = Muted;
        set_muted(&id, true)?;
        Ok(Some(guard))
    }
}

impl Drop for Muted {
    fn drop(&mut self) {
        restore();
    }
}

/// The sound of the default output, given to a callback until dropped.
pub struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// `pcm` gets each piece of sound and returns false to end; `ended` runs once when the
    /// capture ends, however it does. With `mute` nothing is heard here meanwhile.
    pub fn start(
        rate: u32,
        channels: u16,
        mute: bool,
        pcm: impl FnMut(&[u8]) -> bool + Send + 'static,
        ended: impl FnOnce() + Send + 'static,
    ) -> std::result::Result<Capture, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("sound-capture".into())
            .spawn(move || {
                if let Err(e) = capture(rate, channels, mute, pcm, &stopped, &ready_tx) {
                    // The caller hears of it if the capture never began; later it is only logged.
                    if ready_tx.send(Err(e.clone())).is_err() {
                        eprintln!("sound capture: {e}");
                    }
                }
                ended();
            })
            .map_err(|e| e.to_string())?;
        ready_rx.recv().unwrap_or_else(|_| Err("the capture did not start".into()))?;
        Ok(Capture { stop, thread: Some(thread) })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn capture(
    rate: u32,
    channels: u16,
    mute: bool,
    mut give: impl FnMut(&[u8]) -> bool,
    stop: &AtomicBool,
    ready: &std::sync::mpsc::Sender<std::result::Result<(), String>>,
) -> std::result::Result<(), String> {
    let err = |e: windows::core::Error| e.to_string();
    let device = default_output().map_err(|e| format!("no sound output: {e}"))?;
    let format = pcm(rate, channels);
    let frame = usize::from(format.nBlockAlign);
    // SAFETY: each buffer is used only between its GetBuffer and ReleaseBuffer, for the number
    // of frames Windows gave; the clients live to the end of the function.
    unsafe {
        let loopback = client(&device, AUDCLNT_STREAMFLAGS_LOOPBACK, 200, &format).map_err(err)?;
        let input: IAudioCaptureClient = loopback.GetService().map_err(err)?;
        // Loopback gives nothing while nothing plays: silence of our own keeps the stream even.
        let silence = client(&device, 0, 200, &format).map_err(err)?;
        let output: IAudioRenderClient = silence.GetService().map_err(err)?;
        let size = silence.GetBufferSize().map_err(err)?;
        let _muted = if mute { Muted::new(&device)? } else { None };
        silence.Start().map_err(err)?;
        loopback.Start().map_err(err)?;
        let _ = ready.send(Ok(()));
        let mut quiet = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            let free = size - silence.GetCurrentPadding().map_err(err)?.min(size);
            if free > 0 {
                output.GetBuffer(free).map_err(err)?;
                output.ReleaseBuffer(free, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32).map_err(err)?;
            }
            while input.GetNextPacketSize().map_err(err)? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                input.GetBuffer(&mut data, &mut frames, &mut flags, None, None).map_err(err)?;
                let len = frames as usize * frame;
                let go_on = if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    quiet.resize(len, 0);
                    give(&quiet[..len])
                } else {
                    give(std::slice::from_raw_parts(data, len))
                };
                input.ReleaseBuffer(frames).map_err(err)?;
                if !go_on {
                    return Ok(());
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = loopback.Stop();
        let _ = silence.Stop();
    }
    Ok(())
}

/// Plays PCM on the default output until the sender goes; blocks, so give it a thread.
pub fn play(rate: u32, channels: u16, pcm_in: &Receiver<Vec<u8>>) -> std::result::Result<(), String> {
    if !(8_000..=192_000).contains(&rate) || !(1..=2).contains(&channels) {
        return Err(format!("cannot play {rate} Hz, {channels} channels"));
    }
    let err = |e: windows::core::Error| e.to_string();
    let format = pcm(rate, channels);
    let frame = usize::from(format.nBlockAlign);
    let device = default_output().map_err(|e| format!("no sound output: {e}"))?;
    // SAFETY: each buffer is filled for exactly the frames asked for, then released.
    unsafe {
        let client = client(&device, 0, 100, &format).map_err(err)?;
        let out: IAudioRenderClient = client.GetService().map_err(err)?;
        let size = client.GetBufferSize().map_err(err)?;
        client.Start().map_err(err)?;
        let mut waiting: Vec<u8> = Vec::new();
        while let Ok(more) = pcm_in.recv() {
            waiting.extend(more);
            while waiting.len() >= frame {
                let free = size - client.GetCurrentPadding().map_err(err)?.min(size);
                let n = (free as usize).min(waiting.len() / frame);
                if n == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let buf = out.GetBuffer(n as u32).map_err(err)?;
                std::ptr::copy_nonoverlapping(waiting.as_ptr(), buf, n * frame);
                out.ReleaseBuffer(n as u32, 0).map_err(err)?;
                waiting.drain(..n * frame);
            }
        }
        // Let the last of it be heard.
        std::thread::sleep(Duration::from_millis(100));
        let _ = client.Stop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a tone and hears it in the capture; then the volume goes down and back.
    #[test]
    #[ignore = "needs a sound output, and is heard"]
    fn what_plays_is_captured() {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let player = std::thread::spawn(move || play(48_000, 2, &rx));
        let (heard_tx, heard) = std::sync::mpsc::channel();
        let (ended_tx, ended) = std::sync::mpsc::channel();
        let capture = Capture::start(
            48_000,
            2,
            false,
            move |pcm| heard_tx.send(pcm.to_vec()).is_ok(),
            move || ended_tx.send(()).unwrap(),
        )
        .unwrap();
        for i in 0..150 {
            let tone = (0..480).flat_map(|n| {
                let v = (f64::from(i * 480 + n) * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 3000.0;
                [(v as i16).to_le_bytes(), (v as i16).to_le_bytes()].concat()
            });
            tx.send(tone.collect()).unwrap();
        }
        drop(tx);
        player.join().unwrap().unwrap();
        drop(capture);
        ended.recv_timeout(Duration::from_secs(2)).unwrap();
        let pcm: Vec<u8> = heard.try_iter().flatten().collect();
        let loud = pcm.as_chunks::<2>().0.iter().filter(|s| i16::from_le_bytes(**s).abs() > 1000).count();
        println!("{} bytes, {loud} loud samples", pcm.len());
        assert!(loud > 10_000, "the tone is in the capture");
    }

    #[test]
    #[ignore = "needs a real Windows sound output (Wine has no volume), and changes it for a moment"]
    fn volume_goes_down_and_back() {
        let out = outputs().unwrap().into_iter().find(|o| o.default).unwrap();
        println!("{out:?}");
        set_volume(&out.id, 0.5).unwrap();
        let half = outputs().unwrap().into_iter().find(|o| o.id == out.id).unwrap().volume;
        set_volume(&out.id, out.volume).unwrap();
        assert!((half - 0.5).abs() < 0.02, "{half}");
    }
}
