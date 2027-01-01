//! Local file import for Windows. Only the final 16 kHz mono samples stay in memory.
use crate::{audio, state::CancelHandle};
use std::{fs::OpenOptions, io::ErrorKind, path::Path};
use symphonia::core::{audio::SampleBuffer, errors::Error, io::MediaSourceStream, probe::Hint};

const MAX_SECONDS: usize = 2 * 60 * 60;

pub(crate) fn decode_audio(path: &Path, cancel: &CancelHandle) -> Result<Vec<i16>, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ and FILE_FLAG_OPEN_REPARSE_POINT. Refuse a final symlink.
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    let file = options.open(path).map_err(|_| "file")?;
    let meta = file.metadata().map_err(|_| "file")?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("file".into());
    }
    if meta.len() > 1 << 30 {
        return Err("large".into());
    }
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(&hint, stream, &Default::default(), &Default::default())
        .map_err(|_| "decode")?
        .format;
    let track = format.default_track().ok_or("decode")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &Default::default())
        .map_err(|_| "decode")?;
    let mut pcm = Vec::new();
    let mut mono = Vec::new();
    let mut rate = 0;
    loop {
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(_) => return Err("decode".into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = decoder.decode(&packet).map_err(|_| "decode")?;
        if decoded.frames() == 0 {
            continue;
        }
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if !(8_000..=384_000).contains(&spec.rate)
            || !(1..=8).contains(&channels)
            || (rate != 0 && spec.rate != rate)
        {
            return Err("decode".into());
        }
        rate = spec.rate;
        let mut samples = SampleBuffer::<f32>::new(decoded.frames() as u64, spec);
        samples.copy_interleaved_ref(decoded);
        // Resample whole seconds to avoid accumulating rounding errors at packet boundaries.
        for frame in samples.samples().chunks_exact(channels) {
            if pcm.len() >= 16_000 * MAX_SECONDS {
                return Err("large".into());
            }
            mono.push(frame.iter().sum::<f32>() / channels as f32);
            if mono.len() == rate as usize {
                pcm.extend(audio::resample(&mono, rate));
                mono.clear();
            }
        }
    }
    if !mono.is_empty() {
        pcm.extend(audio::resample(&mono, rate));
    }
    if pcm.is_empty() {
        return Err("decode".into());
    }
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_stereo_recording_into_local_speech_input() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("培训.wav");
        let mut wav = audio::pcm_wav(&[12_000, 4_000].repeat(66_150));
        wav[22..24].copy_from_slice(&2u16.to_le_bytes());
        wav[24..28].copy_from_slice(&44_100u32.to_le_bytes());
        wav[28..32].copy_from_slice(&(44_100u32 * 4).to_le_bytes());
        wav[32..34].copy_from_slice(&4u16.to_le_bytes());
        std::fs::write(&path, &wav).unwrap();
        let cancel = CancelHandle::new();
        let pcm = decode_audio(&path, &cancel).unwrap();
        assert_eq!(pcm.len(), 24_000);
        assert!(pcm.iter().all(|&v| (7999..=8000).contains(&v)));
        cancel.cancel();
        assert_eq!(decode_audio(&path, &cancel).unwrap_err(), "cancelled");
        assert_eq!(std::fs::read(&path).unwrap(), wav);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
