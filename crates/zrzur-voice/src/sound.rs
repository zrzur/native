//! The app's short sounds (the ringtones, a screen share starting or
//! ending), played on the chosen speakers outside the call's audio engine:
//! the web app's `Sounds` store plays the same files.
//!
//! A [`Sound`] plays on a thread of its own (a cpal stream is not `Send`)
//! and stops when dropped; a looped one (a ringtone) plays until then.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cpal::traits::{DeviceTrait, StreamTrait};

use crate::audio;

/// PCM samples of a WAV file, mono, as floats, and its rate
pub struct Clip {
    pub rate: u32,
    pub samples: Vec<f32>,
}

/// Read a PCM 16-bit WAV (the web app's sound files); channels are mixed
/// to mono.
pub fn decode_wav(bytes: &[u8]) -> Option<Clip> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let (mut channels, mut rate, mut bits) = (0u16, 0u32, 0u16);
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = bytes.get(at + 8..(at + 8 + len).min(bytes.len()))?;
        if id == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            if bits != 16 || channels == 0 || rate == 0 {
                return None;
            }
            let ch = channels as usize;
            let samples = body
                .chunks_exact(2 * ch)
                .map(|f| {
                    f.chunks_exact(2)
                        .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                        .sum::<f32>()
                        / ch as f32
                })
                .collect();
            return Some(Clip { rate, samples });
        }
        at += 8 + len + (len & 1);
    }
    None
}

/// Longest a soundboard sound plays (the server refuses longer ones too)
pub const SOUND_MAX_MS: u32 = 5_200;

impl Clip {
    /// Memory the samples take
    pub fn bytes(&self) -> usize {
        self.samples.len() * 4
    }
}

/// Decode a soundboard file (mp3, ogg vorbis or wav), mixed to mono and
/// cut to [`SOUND_MAX_MS`]: a longer file never keeps its whole length.
pub fn decode(bytes: Vec<u8>) -> anyhow::Result<Clip> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let probed = symphonia::default::get_probe().format(
        &Hint::new(),
        stream,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| anyhow::anyhow!("no audio track"))?;
    let id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(48_000);
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    let max = (rate as u64 * SOUND_MAX_MS as u64 / 1000) as usize;
    let mut samples = Vec::with_capacity(max.min(rate as usize));
    let mut scratch: Option<SampleBuffer<f32>> = None;
    while samples.len() < max {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(_)) | Err(Error::ResetRequired) => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e.into()),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let need = decoded.capacity() as u64;
        if scratch
            .as_ref()
            .is_none_or(|b| (b.capacity() as u64) < need * ch as u64)
        {
            scratch = Some(SampleBuffer::new(need, spec));
        }
        let buf = scratch.as_mut().expect("made above");
        buf.copy_interleaved_ref(decoded);
        for frame in buf.samples().chunks_exact(ch) {
            if samples.len() >= max {
                break;
            }
            samples.push(frame.iter().sum::<f32>() / ch as f32);
        }
    }
    if samples.is_empty() {
        anyhow::bail!("no samples");
    }
    samples.shrink_to_fit();
    Ok(Clip { rate, samples })
}

/// A sound playing; it stops when dropped
pub struct Sound {
    stop: Arc<AtomicBool>,
}

impl Sound {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Stopped, or played to its end
    pub fn ended(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Play `clip` on the speakers named `output` (empty: the system's),
/// `volume` 0..1, again and again while `looped`.
pub fn play(clip: Arc<Clip>, output: &str, volume: f32, looped: bool) -> Sound {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let output = output.to_owned();
    let _ = std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            if let Err(e) = run(&clip, &output, volume, looped, &s) {
                log::debug!("sound: {e:#}");
            }
            // over: [`Sound::ended`]
            s.store(true, Ordering::Relaxed);
        });
    Sound { stop }
}

fn run(
    clip: &Clip,
    output: &str,
    volume: f32,
    looped: bool,
    stop: &Arc<AtomicBool>,
) -> anyhow::Result<()> {
    let (device, _) =
        audio::find_device(false, output).ok_or_else(|| anyhow::anyhow!("no speakers"))?;
    let supported = audio::best_config(&device, false)?;
    let config = audio::steady_config(&supported);
    let channels = (config.channels as usize).max(1);
    // the clip at the device's rate, once (a ringtone is a few seconds)
    let step = clip.rate as f64 / config.sample_rate as f64;
    let n = (clip.samples.len() as f64 / step) as usize;
    let pcm: Arc<Vec<f32>> = Arc::new(
        (0..n)
            .map(|i| {
                let pos = i as f64 * step;
                let j = pos as usize;
                let f = (pos - j as f64) as f32;
                let a = clip.samples.get(j).copied().unwrap_or(0.0);
                let b = clip.samples.get(j + 1).copied().unwrap_or(a);
                (a + (b - a) * f) * volume
            })
            .collect(),
    );
    let done = Arc::new(AtomicBool::new(false));
    let (d, st) = (done.clone(), stop.clone());
    let mut at = 0usize;
    let mut fill = move |out: &mut [f32]| {
        for frame in out.chunks_mut(channels) {
            let s = if st.load(Ordering::Relaxed) || pcm.is_empty() {
                0.0
            } else if at < pcm.len() {
                at += 1;
                pcm[at - 1]
            } else if looped {
                at = 1;
                pcm[0]
            } else {
                d.store(true, Ordering::Relaxed);
                0.0
            };
            frame.fill(s);
        }
    };
    let broken = Arc::new(AtomicBool::new(false));
    let err = audio::on_stream_error("sound", broken.clone());
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            device.build_output_stream::<f32, _, _>(config, move |o, _| fill(o), err, None)?
        }
        _ => {
            let mut buf = Vec::with_capacity(4096);
            device.build_output_stream::<i16, _, _>(
                config,
                move |o: &mut [i16], _| {
                    buf.resize(o.len(), 0.0);
                    fill(&mut buf);
                    for (o, s) in o.iter_mut().zip(buf.iter()) {
                        *o = (s * 32767.0) as i16;
                    }
                },
                err,
                None,
            )?
        }
    };
    stream.play()?;
    while !stop.load(Ordering::Relaxed)
        && !done.load(Ordering::Relaxed)
        && !broken.load(Ordering::Relaxed)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    // let the last buffer play out
    std::thread::sleep(Duration::from_millis(60));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_decodes_through_symphonia_too() {
        let mut wav = Vec::new();
        let n = 4800u32;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + n * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&96_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(n * 2).to_le_bytes());
        for i in 0..n {
            wav.extend_from_slice(&((i as i16 % 100) * 100).to_le_bytes());
        }
        let clip = super::decode(wav).expect("decodes");
        assert_eq!(clip.rate, 48_000);
        assert_eq!(clip.samples.len(), n as usize);
    }

    #[test]
    fn a_wav_is_read() {
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&[1, 0, 2, 0]);
        w.extend_from_slice(&44100u32.to_le_bytes());
        w.extend_from_slice(&[0; 4]);
        w.extend_from_slice(&[4, 0, 16, 0]);
        w.extend_from_slice(b"data");
        w.extend_from_slice(&8u32.to_le_bytes());
        for s in [16384i16, 16384, -16384, 0] {
            w.extend_from_slice(&s.to_le_bytes());
        }
        let c = decode_wav(&w).unwrap();
        assert_eq!(c.rate, 44100);
        assert_eq!(c.samples, vec![0.5, -0.25]);
    }
}
