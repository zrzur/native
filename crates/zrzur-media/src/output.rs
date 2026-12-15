//! The speakers: a cpal stream on the player's thread fed from a queue.
//! The frames it has really played are the player's clock (the picture
//! follows the sound, as in a browser), so a gap in the sound holds the
//! picture instead of letting it run ahead.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use anyhow::{Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;

/// What the player and the device callback share
#[derive(Default)]
pub struct Queue {
    /// interleaved samples at the device's rate and channels
    pub samples: Mutex<VecDeque<f32>>,
    /// frames played since the last [`Queue::clear`]
    pub played: AtomicU64,
    /// volume 0..1 as f32 bits
    pub volume: AtomicU32,
    pub muted: AtomicBool,
    pub broken: AtomicBool,
}

impl Queue {
    pub fn new(volume: f32) -> Arc<Self> {
        let q = Self::default();
        q.volume.store(volume.to_bits(), Ordering::Relaxed);
        Arc::new(q)
    }

    pub fn clear(&self) {
        self.samples.lock().clear();
        self.played.store(0, Ordering::Relaxed);
    }

    pub fn queued(&self) -> usize {
        self.samples.lock().len()
    }

    fn fill(&self, out: &mut [f32], channels: usize) {
        let gain = if self.muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.volume.load(Ordering::Relaxed))
        };
        // the web's volume slider is linear on the element; so is this
        let mut q = self.samples.lock();
        let n = out.len().min(q.len()) / channels * channels;
        for (o, s) in out.iter_mut().zip(q.drain(..n)) {
            *o = s * gain;
        }
        drop(q);
        out[n..].fill(0.0);
        self.played
            .fetch_add((n / channels) as u64, Ordering::Relaxed);
    }
}

/// An open speaker stream (stays on the thread that made it)
pub struct Output {
    stream: cpal::Stream,
    pub rate: u32,
    pub channels: u16,
    playing: bool,
}

/// The device named `name` (as Voice & Video lists it), else the system's
fn device(name: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if !name.is_empty()
        && let Ok(mut it) = host.output_devices()
        && let Some(d) = it.find(|d| d.description().is_ok_and(|x| x.name() == name))
    {
        return Some(d);
    }
    host.default_output_device()
}

/// The system's own id of the speakers named `name` in Voice & Video (an
/// ALSA PCM name on Linux, for GStreamer's `alsasink device=`; a Core Audio
/// device UID on macOS, for AVPlayer's `audioOutputDeviceUniqueID`).
/// `None`: nothing chosen, or not there now (unplugged): the system's
/// default plays it.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn device_id(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let host = cpal::default_host();
    let d = host
        .output_devices()
        .ok()?
        .find(|d| d.description().is_ok_and(|x| x.name() == name))?;
    d.id().ok().map(|id| id.id().to_owned())
}

impl Output {
    pub fn open(name: &str, queue: Arc<Queue>) -> Result<Output> {
        let device = device(name).ok_or_else(|| anyhow!("no speakers"))?;
        let supported = device.default_output_config()?;
        let mut config = supported.config();
        // ~20 ms device buffers: steady under load, as the voice engine
        let want = config.sample_rate / 50;
        if let cpal::SupportedBufferSize::Range { min, max } = supported.buffer_size()
            && *min <= want
            && want <= *max
        {
            config.buffer_size = cpal::BufferSize::Fixed(want);
        }
        let channels = config.channels.max(1);
        log::debug!(
            "media speakers: {} Hz, {} channels, {:?}, {:?}",
            config.sample_rate,
            channels,
            supported.sample_format(),
            config.buffer_size
        );
        let ch = channels as usize;
        queue.broken.store(false, Ordering::Relaxed);
        let q2 = queue.clone();
        let err = move |e: cpal::Error| {
            log::warn!("media speakers: {e}");
            q2.broken.store(true, Ordering::Relaxed);
        };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                let q = queue.clone();
                device.build_output_stream(
                    config.clone(),
                    move |o: &mut [f32], _| q.fill(o, ch),
                    err,
                    None,
                )?
            }
            cpal::SampleFormat::I16 => {
                let q = queue.clone();
                let mut buf = Vec::new();
                device.build_output_stream(
                    config.clone(),
                    move |o: &mut [i16], _| {
                        buf.resize(o.len(), 0.0);
                        q.fill(&mut buf, ch);
                        for (o, s) in o.iter_mut().zip(&buf) {
                            *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                        }
                    },
                    err,
                    None,
                )?
            }
            f => return Err(anyhow!("speaker sample format {f:?}")),
        };
        // made paused: nothing runs until play
        let _ = stream.pause();
        Ok(Output {
            stream,
            rate: config.sample_rate,
            channels,
            playing: false,
        })
    }

    pub fn set_playing(&mut self, on: bool) {
        if on != self.playing {
            self.playing = on;
            let _ = if on {
                self.stream.play().map_err(|e| e.to_string())
            } else {
                self.stream.pause().map_err(|e| e.to_string())
            };
        }
    }
}

/// Fit PCM from the reader (`from` rate/channels) to the speakers
/// (`to`), appending to `out`. Media Foundation usually converts already;
/// this is the fallback (linear resampling, channels mixed or copied).
pub struct Fit {
    from: (u32, u16),
    to: (u32, u16),
    /// position in the source between calls
    pos: f64,
    last: Vec<f32>,
}

impl Fit {
    pub fn new(from: (u32, u16), to: (u32, u16)) -> Self {
        Fit {
            from,
            to,
            pos: 0.0,
            last: vec![0.0; from.1.max(1) as usize],
        }
    }

    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.last.iter_mut().for_each(|s| *s = 0.0);
    }

    fn map(&self, frame: &[f32], out: &mut VecDeque<f32>) {
        let (fc, tc) = (self.from.1 as usize, self.to.1 as usize);
        for c in 0..tc {
            let s = if fc == tc {
                frame[c]
            } else if fc == 1 {
                frame[0]
            } else if tc == 1 {
                frame.iter().sum::<f32>() / fc as f32
            } else {
                frame[c.min(fc - 1)]
            };
            out.push_back(s);
        }
    }

    pub fn push(&mut self, input: &[f32], out: &mut VecDeque<f32>) {
        let fc = self.from.1.max(1) as usize;
        if self.from == self.to {
            out.extend(input.iter().copied());
            return;
        }
        let frames = input.len() / fc;
        if self.from.0 == self.to.0 {
            for f in input.chunks_exact(fc) {
                self.map(f, out);
            }
            return;
        }
        let step = self.from.0 as f64 / self.to.0 as f64;
        let mut tmp = vec![0.0f32; fc];
        // pos is relative to the frame before `input` (index -1 = last)
        while self.pos < frames as f64 {
            let i = self.pos.floor();
            let t = (self.pos - i) as f32;
            let i = i as isize;
            for c in 0..fc {
                let a = if i < 0 {
                    self.last[c]
                } else {
                    input[i as usize * fc + c]
                };
                let b = if i + 1 < frames as isize {
                    input[(i + 1) as usize * fc + c]
                } else {
                    a
                };
                tmp[c] = a + (b - a) * t;
            }
            self.map(&tmp, out);
            self.pos += step;
        }
        self.pos -= frames as f64;
        if frames > 0 {
            self.last
                .copy_from_slice(&input[(frames - 1) * fc..frames * fc]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_format_passes_through() {
        let mut f = Fit::new((48_000, 2), (48_000, 2));
        let mut out = VecDeque::new();
        f.push(&[0.1, 0.2, 0.3, 0.4], &mut out);
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn resampling_keeps_the_length() {
        let mut f = Fit::new((44_100, 1), (48_000, 2));
        let mut out = VecDeque::new();
        for _ in 0..10 {
            f.push(&vec![0.5; 4410], &mut out);
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48_000).abs() < 4, "{frames}");
        assert!(out.iter().all(|s| (*s - 0.5).abs() < 1e-4 || *s == 0.0));
    }

    #[test]
    fn the_queue_counts_what_played() {
        let q = Queue::new(1.0);
        q.samples.lock().extend([1.0f32; 10]);
        let mut out = [0.0f32; 16];
        q.fill(&mut out, 2);
        assert_eq!(q.played.load(Ordering::Relaxed), 5);
        assert_eq!(out[10], 0.0);
    }
}
