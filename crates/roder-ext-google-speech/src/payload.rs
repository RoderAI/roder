//! Google Cloud Speech-to-Text v1/v2 model catalog and payload mapping.

use base64::Engine;
use roder_api::speech::{
    SpeechCapabilities, SpeechModelDescriptor, SpeechSegment, SpeechTranscriptionRequest,
    SpeechTranscriptionResult,
};
use serde_json::{Value, json};

use crate::provider::GoogleSpeechConfig;

pub fn google_speech_models() -> Vec<SpeechModelDescriptor> {
    vec![
        model("chirp_3", "Chirp 3", "Google latest multilingual ASR model"),
        model("chirp", "Chirp", "Google Universal Speech Model"),
        model(
            "latest_long",
            "Latest Long",
            "Google latest long-form model",
        ),
        model(
            "latest_short",
            "Latest Short",
            "Google latest short-command model",
        ),
        model("long", "Long", "Google long-form Speech-to-Text model"),
        model("short", "Short", "Google short-form Speech-to-Text model"),
    ]
}

fn model(id: &str, name: &str, description: &str) -> SpeechModelDescriptor {
    SpeechModelDescriptor {
        id: id.to_string(),
        name: name.to_string(),
        description: Some(description.to_string()),
        capabilities: SpeechCapabilities {
            batch: true,
            streaming: false,
            diarization: id != "chirp",
            timestamps: true,
            language_hints: true,
            prompt: false,
        },
    }
}

pub(crate) fn google_recognize_v2_url(config: &GoogleSpeechConfig, project_id: &str) -> String {
    format!(
        "{}/v2/projects/{}/locations/{}/recognizers/_:recognize",
        config.endpoint.trim_end_matches('/'),
        project_id,
        config.location
    )
}

pub(crate) fn google_recognize_v1_url(config: &GoogleSpeechConfig) -> String {
    format!(
        "{}/v1/speech:recognize",
        config.endpoint.trim_end_matches('/')
    )
}

pub(crate) fn google_recognize_v2_body(request: &SpeechTranscriptionRequest) -> Value {
    let language = request
        .language
        .clone()
        .unwrap_or_else(|| "en-US".to_string());
    let mut features = json!({
        "enableAutomaticPunctuation": true,
        "enableWordTimeOffsets": request.diarization,
    });
    if request.diarization {
        features["diarizationConfig"] = json!({
            "minSpeakerCount": 2,
            "maxSpeakerCount": 6,
        });
    }
    json!({
        "config": {
            "autoDecodingConfig": {},
            "languageCodes": [language],
            "model": request.model,
            "features": features,
        },
        "content": base64::engine::general_purpose::STANDARD.encode(&request.audio.bytes),
    })
}

pub(crate) fn google_recognize_v1_body(request: &SpeechTranscriptionRequest) -> Value {
    let language = request
        .language
        .clone()
        .unwrap_or_else(|| "en-US".to_string());
    let mut config = json!({
        "languageCode": language,
        "model": google_recognize_v1_model(&request.model),
        "enableAutomaticPunctuation": true,
        "enableWordTimeOffsets": request.diarization,
    });
    if request.diarization {
        config["diarizationConfig"] = json!({
            "enableSpeakerDiarization": true,
            "minSpeakerCount": 2,
            "maxSpeakerCount": 6,
        });
    }
    json!({
        "config": config,
        "audio": {
            "content": base64::engine::general_purpose::STANDARD.encode(&request.audio.bytes),
        },
    })
}

fn google_recognize_v1_model(model: &str) -> &str {
    match model {
        "latest_short" | "short" => "latest_short",
        "latest_long" | "long" | "chirp" | "chirp_3" => "latest_long",
        other => other,
    }
}

pub(crate) fn transcription_result_from_google(value: Value) -> SpeechTranscriptionResult {
    let alternatives = value
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|result| result.get("alternatives")?.as_array()?.first());
    let mut text_parts = Vec::new();
    let mut segments = Vec::new();
    for alternative in alternatives {
        if let Some(transcript) = alternative.get("transcript").and_then(Value::as_str) {
            text_parts.push(transcript.to_string());
            segments.push(SpeechSegment {
                text: transcript.to_string(),
                start_millis: None,
                end_millis: None,
                speaker: None,
                confidence: alternative
                    .get("confidence")
                    .and_then(Value::as_f64)
                    .map(|value| value as f32),
            });
        }
        if let Some(words) = alternative.get("words").and_then(Value::as_array) {
            for word in words {
                if let Some(segment) = word_segment_from_google(word) {
                    segments.push(segment);
                }
            }
        }
    }
    SpeechTranscriptionResult {
        text: text_parts.join(" "),
        language: value
            .pointer("/results/0/languageCode")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        duration_millis: None,
        segments,
        provider_response_id: None,
        metadata: value,
    }
}

fn word_segment_from_google(value: &Value) -> Option<SpeechSegment> {
    let text = value
        .get("word")
        .or_else(|| value.get("transcript"))
        .and_then(Value::as_str)?
        .to_string();
    Some(SpeechSegment {
        text,
        start_millis: value
            .get("startOffset")
            .and_then(Value::as_str)
            .and_then(google_duration_to_millis),
        end_millis: value
            .get("endOffset")
            .and_then(Value::as_str)
            .and_then(google_duration_to_millis),
        speaker: value
            .get("speakerLabel")
            .or_else(|| value.get("speakerTag"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
        confidence: value
            .get("confidence")
            .and_then(Value::as_f64)
            .map(|value| value as f32),
    })
}

fn google_duration_to_millis(value: &str) -> Option<u64> {
    let seconds = value.strip_suffix('s')?.parse::<f64>().ok()?;
    Some((seconds * 1000.0).round() as u64)
}
