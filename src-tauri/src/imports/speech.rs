//! Local speech recognition for an explicitly selected file, independent of live capture.
use crate::{
    ai, audio,
    state::{AppState, CancelHandle},
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const RATE: usize = 16_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub endpoint: String,
    pub model: String,
    pub separate_speakers: bool,
    // Empty or "auto" keeps the service's automatic language choice.
    #[serde(default)]
    pub language: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub start_ms: usize,
    pub end_ms: usize,
    pub text: String,
    pub cluster: Option<usize>,
}

#[derive(Deserialize)]
struct Segment {
    start: f64,
    end: f64,
    text: String,
    speaker: Option<String>,
}

#[derive(Deserialize)]
struct ResultBody {
    text: Option<String>,
    #[serde(default)]
    segments: Vec<Segment>,
}

// A file must supply complete timings. Do not fall back to a top-level summary,
// skip damaged rows or clip the last turn as we may do for an audio chunk.
pub(super) fn file_segments(raw: &str, max_turns: usize) -> Option<Vec<Turn>> {
    let body: ResultBody = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if body.segments.is_empty() || body.segments.len() > max_turns {
        return None;
    }
    let mut separate = false;
    for segment in &body.segments {
        if segment.end > 7200. || segment.text.trim().is_empty() || segment.text.contains('\0') {
            return None;
        }
        if let Some(label) = &segment.speaker {
            if label.chars().count() > 120 || label.chars().any(char::is_control) {
                return None;
            }
            separate |= !label.trim().is_empty();
        }
    }
    turns(body, 0, 7_200_000, separate).ok()
}

fn turns(
    response: ResultBody,
    offset: usize,
    length: usize,
    separate: bool,
) -> Result<Vec<Turn>, String> {
    let mut people = Vec::new();
    let mut out = Vec::new();
    for s in response.segments {
        let text = s.text.trim();
        if text.is_empty() {
            continue;
        }
        let start = (s.start * 1000.).round() as usize;
        let end = ((s.end * 1000.).round() as usize).min(length);
        if s.start < 0. || start >= end || text.len() > 64_000 {
            return Err("segments".into());
        }
        // Service labels are arbitrary. Keep only a recording-local group number.
        let cluster = if separate {
            s.speaker
                .filter(|name| !name.trim().is_empty())
                .map(|name| {
                    if let Some(index) = people.iter().position(|n| n == &name) {
                        return index;
                    }
                    people.push(name);
                    people.len() - 1
                })
        } else {
            None
        };
        if people.len() > 128 {
            return Err("segments".into());
        }
        out.push(Turn {
            start_ms: offset + start,
            end_ms: offset + end,
            text: text.into(),
            cluster,
        });
    }
    if separate && people.is_empty() {
        return Err("speakersUnavailable".into());
    }
    if out.is_empty() {
        let text = response.text.ok_or("incomplete")?;
        if !text.trim().is_empty() {
            out.push(Turn {
                start_ms: offset,
                end_ms: offset + length,
                text: text.trim().into(),
                cluster: None,
            });
        }
    }
    out.sort_by_key(|s| s.start_ms);
    Ok(out)
}

impl Request {
    pub fn validate(&self, configured: &str) -> Result<String, String> {
        let base = ai::validate_local_endpoint(configured).map_err(|_| "destination")?;
        if self.endpoint != configured
            || base.contains(['?', '#'])
            || self.model.trim().is_empty()
            || self.model.len() > 180
            || self.model.chars().any(char::is_control)
        {
            return Err("destination".into());
        }
        Ok(format!("{base}/audio/transcriptions"))
    }

    pub async fn recognize(
        &self,
        state: &AppState,
        pcm: &[i16],
        cancel: &CancelHandle,
        progress: impl Fn(usize),
    ) -> Result<Vec<Turn>, String> {
        // Do not merge speaker IDs from different requests. Many engines restart numbering.
        let chunk_size = if self.separate_speakers {
            pcm.len().max(1)
        } else {
            RATE * 25
        };
        let mut output = Vec::new();
        for (index, chunk) in pcm.chunks(chunk_size).enumerate() {
            if cancel.is_cancelled() {
                return Err("cancelled".into());
            }
            let settings = state.inner.lock().await.settings.clone();
            if settings.stt_model.trim() != self.model.trim() {
                return Err("destination".into());
            }
            let endpoint = self.validate(&settings.stt_url)?;
            let language = self.language.trim();
            let language = if language.is_empty() || language.eq_ignore_ascii_case("auto") {
                "auto"
            } else {
                language
            };
            let mut form = audio::speech_form(
                audio::pcm_wav(chunk),
                &self.model,
                (!self.separate_speakers).then_some(language),
            )
            .ok_or("audio")?;
            if self.separate_speakers {
                form = form
                    .text("response_format", "diarized_json")
                    .text("chunking_strategy", "auto");
            }
            let operation = async {
                let mut res = state
                    .http
                    .for_endpoint(&endpoint)
                    .post(&endpoint)
                    .multipart(form)
                    .timeout(Duration::from_secs(if self.separate_speakers {
                        900
                    } else {
                        90
                    }))
                    .send()
                    .await
                    .map_err(|_| "network")?;
                if !res.status().is_success() {
                    return Err(if self.separate_speakers {
                        "speakersUnavailable"
                    } else {
                        "transcription"
                    });
                }
                let mut bytes = Vec::new();
                while let Some(data) = res.chunk().await.map_err(|_| "network")? {
                    if bytes.len() + data.len() > 4_000_000 {
                        return Err("large");
                    }
                    bytes.extend_from_slice(&data);
                }
                serde_json::from_slice::<ResultBody>(&bytes).map_err(|_| "incomplete")
            };
            let response = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err("cancelled".into()),
                result = operation => result?,
            };
            let offset = index * chunk_size;
            output.extend(turns(
                response,
                offset * 1000 / RATE,
                (chunk.len() * 1000).div_ceil(RATE),
                self.separate_speakers,
            )?);
            progress((offset + chunk.len()) * 100 / pcm.len());
        }
        if output.is_empty() {
            return Err("empty".into());
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_channel_two_speakers_and_no_fabricated_groups() {
        let input = serde_json::json!({"segments":[
            {"text":"First.","start":0,"end":1,"speaker":"one"},
            {"text":"Reply.","start":1,"end":2,"speaker":"two"},
            {"text":"Last.","start":2,"end":3,"speaker":"one"}
        ]});
        let result = turns(serde_json::from_value(input).unwrap(), 0, 3100, true).unwrap();
        assert_eq!(
            result.iter().map(|s| s.cluster).collect::<Vec<_>>(),
            [Some(0), Some(1), Some(0)]
        );
        let plain = || ResultBody {
            text: Some("Only text".into()),
            segments: vec![],
        };
        assert!(turns(plain(), 0, 3000, true).is_err());
        assert_eq!(turns(plain(), 25000, 500, false).unwrap()[0].end_ms, 25500);
    }
}
