//! The web's `voice.ts` `readVoice` + `toBars` (lane msgx, agreed in
//! `native-test/inv/media-api.md`): a voice message's waveform and its
//! real duration, decoded once (Media Foundation on Windows, GStreamer on Linux,
//! AVAssetReader on macOS; mono 48 kHz float). Blocking: call it off the UI thread.

use anyhow::Result;

#[cfg(windows)]
use crate::{fetch, mf};

/// `count` bars and the length of `src` on Linux (GStreamer) and macOS
/// (AVAssetReader): the file is fetched whole first, as on Windows, then
/// decoded to mono 48 kHz.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn read_voice(src: &str, count: usize) -> Result<(Vec<f32>, f64)> {
    let remote = src.starts_with("http://") || src.starts_with("https://");
    let temp = if remote {
        Some(crate::fetch::download(src, &|_: f64| {}, &|| false)?)
    } else {
        None
    };
    let path = match &temp {
        Some(t) => t.path().to_path_buf(),
        None => std::path::PathBuf::from(src),
    };
    // ten minutes of sound at most
    let max = 48_000 * 600;
    #[cfg(target_os = "linux")]
    let mono = crate::gst::read_mono(&path, max)?;
    #[cfg(target_os = "macos")]
    let mono = crate::avf::read_mono(&path, max)?;
    let duration = mono.len() as f64 / 48_000.0;
    Ok((to_bars(&mono, count), duration))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn read_voice(_src: &str, _count: usize) -> Result<(Vec<f32>, f64)> {
    anyhow::bail!("no audio decoder on this system")
}

/// `count` bars between 0.08 and 1 (loudest bar = 1) and the length in
/// seconds of `src` (an http(s) URL or a local path).
#[cfg(windows)]
pub fn read_voice(src: &str, count: usize) -> Result<(Vec<f32>, f64)> {
    let remote = src.starts_with("http://") || src.starts_with("https://");
    let temp = if remote {
        Some(fetch::download(src, &|_: f64| {}, &|| false)?)
    } else {
        None
    };
    let path = match &temp {
        Some(t) => t.path().to_string_lossy().into_owned(),
        None => src.to_owned(),
    };
    // (lane media) Ogg/WebM Opus: Media Foundation has no reader for them
    // (MF_E_UNSUPPORTED_BYTESTREAM_TYPE without the Store's extensions)
    if crate::opus::available()
        && let Ok(data) = std::fs::read(&path)
        && crate::opus::is_candidate(&data)
        && let Ok(pcm) = crate::opus::decode(&data)
    {
        return Ok((to_bars(&pcm.mono(), count), pcm.seconds()));
    }
    let _session = mf::Session::new()?;
    let mut reader = mf::Reader::open(&path, false, true, false, (48_000, 1), (0, 0))?;
    let mut samples: Vec<f32> = Vec::new();
    loop {
        match reader.read()? {
            mf::Read::Audio { sample, .. } => mf::copy_audio(&sample, &mut samples)?,
            mf::Read::End => break,
            _ => {}
        }
        // ten minutes of sound at most
        if samples.len() > 48_000 * 600 {
            break;
        }
    }
    let channels = reader
        .audio_format
        .map(|(_, c)| c.max(1) as usize)
        .unwrap_or(1);
    let rate = reader
        .audio_format
        .map(|(r, _)| r.max(1) as f64)
        .unwrap_or(48_000.);
    let mono: Vec<f32> = if channels == 1 {
        samples
    } else {
        samples
            .chunks(channels)
            .map(|c| c.iter().sum::<f32>() / c.len() as f32)
            .collect()
    };
    let duration = if mono.is_empty() {
        reader.duration
    } else {
        mono.len() as f64 / rate
    };
    Ok((to_bars(&mono, count), duration))
}

/// `toBars`: RMS of `count` equal slices, scaled so the loudest is 1, at
/// least 0.08.
pub fn to_bars(samples: &[f32], count: usize) -> Vec<f32> {
    let count = count.max(1);
    let size = (samples.len() / count).max(1);
    let bars: Vec<f32> = (0..count)
        .map(|bar| {
            let start = (bar * size).min(samples.len());
            let end = (start + size).min(samples.len());
            if end > start {
                (samples[start..end].iter().map(|s| s * s).sum::<f32>() / (end - start) as f32)
                    .sqrt()
            } else {
                0.
            }
        })
        .collect();
    let max = bars.iter().cloned().fold(1e-6f32, f32::max);
    bars.into_iter().map(|v| (v / max).max(0.08)).collect()
}

#[cfg(test)]
mod tests {
    use super::to_bars;

    /// `ZRZUR_WAVE_FILE=<path> cargo test -p zrzur-media wave_of_file -- --nocapture`
    #[test]
    fn wave_of_file() {
        let Ok(path) = std::env::var("ZRZUR_WAVE_FILE") else {
            return;
        };
        let (bars, d) = super::read_voice(&path, 40).expect("read_voice");
        println!("{d:.2} s {bars:?}");
        assert_eq!(bars.len(), 40);
        assert!(d > 0.);
    }

    #[test]
    fn bars_scale_to_the_loudest() {
        let mut s = vec![0.0f32; 400];
        for v in &mut s[300..] {
            *v = 0.5;
        }
        let b = to_bars(&s, 4);
        assert_eq!(b.len(), 4);
        assert!((b[3] - 1.0).abs() < 1e-6);
        assert!((b[0] - 0.08).abs() < 1e-6);
    }
}
