//! Groq cloud transcription.
//!
//! Orate's Windows port transcribes with Groq's hosted
//! `whisper-large-v3-turbo` (falling back to `whisper-large-v3` for very long
//! recordings), polished afterwards by the LLM post-processing step. Handy's
//! transcription pipeline is local-model only, so a cloud "model" is offered
//! in the model registry and intercepted here before the local engine is
//! touched.

use std::io::Cursor;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Deserialize;
use tauri::AppHandle;

use crate::managers::transcription::Transcription;
use crate::settings::{get_settings, AppSettings};

pub const GROQ_MODEL_ID: &str = "groq-whisper-large-v3-turbo";
const GROQ_STT_ENDPOINT: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const GEMINI_MODEL: &str = "gemini-3.1-flash-lite";
const SAMPLE_RATE: u32 = 16_000;
/// Recordings longer than this use the full whisper-large-v3 model, matching
/// the Linux script's `long_recording_threshold`.
const LONG_RECORDING_SECS: usize = 1000;

pub fn is_cloud_model(model_id: &str) -> bool {
    model_id == GROQ_MODEL_ID
}

/// Join the user's Custom Words into one comma-separated glossary list, capped
/// so it fits comfortably in Whisper's prompt window. Shared with the polish
/// step so the LLM sees the same names.
pub fn vocabulary_list(words: &[String]) -> Option<String> {
    const MAX_CHARS: usize = 600;
    let mut out = String::new();
    for word in words {
        let word = word.trim();
        if word.is_empty() || out.split(", ").any(|w| w == word) {
            continue;
        }
        let extra = if out.is_empty() { 0 } else { 2 };
        if out.len() + extra + word.len() > MAX_CHARS {
            break;
        }
        if extra > 0 {
            out.push_str(", ");
        }
        out.push_str(word);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn vocabulary_prompt(settings: &AppSettings) -> Option<String> {
    vocabulary_list(&settings.custom_words)
        .map(|list| format!("Glossary of names and terms: {list}."))
}

/// The Groq API key lives in the existing Groq post-processing provider
/// settings (`post_process_api_keys["groq"]`) so it only has to be entered
/// once. `GROQ_API_KEY` in the environment is a convenience fallback.
fn groq_api_key(settings: &AppSettings) -> Option<String> {
    let from_settings = settings
        .post_process_api_keys
        .get("groq")
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty());
    from_settings.or_else(|| {
        std::env::var("GROQ_API_KEY")
            .ok()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
    })
}

fn encode_wav(samples: &[f32]) -> Result<Vec<u8>> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut cursor = Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    {
        let mut writer = WavWriter::new(&mut cursor, spec)?;
        for &sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer.write_sample(value)?;
        }
        writer.finalize()?;
    }
    Ok(cursor.into_inner())
}

fn stt_model_for(sample_count: usize) -> &'static str {
    if sample_count / SAMPLE_RATE as usize > LONG_RECORDING_SECS {
        "whisper-large-v3"
    } else {
        "whisper-large-v3-turbo"
    }
}

#[derive(Deserialize)]
struct GroqResponse {
    text: Option<String>,
}

/// Transcribe `samples` (16 kHz mono f32) with Groq's hosted Whisper.
///
/// The HTTP call runs on its own OS thread so this synchronous entry point is
/// safe to call from both the async command path and blocking callers.
pub fn transcribe(app: &AppHandle, samples: Vec<f32>) -> Result<Transcription> {
    let started = Instant::now();
    let settings = get_settings(app);
    let api_key = groq_api_key(&settings).ok_or_else(|| {
        anyhow!("Groq API key is not set. Add it under Settings > Post-processing > Groq.")
    })?;
    if samples.is_empty() {
        return Ok(Transcription {
            text: String::new(),
            language: None,
        });
    }

    let language = settings.selected_language.clone();
    let prompt = vocabulary_prompt(&settings);
    let sample_count = samples.len();
    let text = std::thread::spawn(move || -> Result<String> {
        tauri::async_runtime::block_on(async move {
            let wav = encode_wav(&samples)?;
            let mut form = reqwest::multipart::Form::new()
                .part(
                    "file",
                    reqwest::multipart::Part::bytes(wav)
                        .file_name("recording.wav")
                        .mime_str("audio/wav")?,
                )
                .text("model", stt_model_for(sample_count))
                .text("response_format", "json")
                .text("temperature", "0");
            if let Some(prompt) = prompt {
                form = form.text("prompt", prompt);
            }
            let requested = language.trim();
            if !requested.is_empty() && requested != "auto" {
                let code = requested
                    .split(&['-', '_'][..])
                    .next()
                    .unwrap_or(requested);
                form = form.text("language", code.to_string());
            }

            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .context("Failed to create HTTP client")?;
            let response = client
                .post(GROQ_STT_ENDPOINT)
                .bearer_auth(api_key)
                .multipart(form)
                .send()
                .await
                .context("Groq transcription request failed")?;
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            if !status.is_success() {
                let snippet: String = body.chars().take(300).collect();
                return Err(anyhow!(
                    "Groq transcription failed ({}): {}",
                    status,
                    snippet
                ));
            }
            let parsed: GroqResponse = serde_json::from_str(&body)
                .context("Groq transcription returned an unexpected response")?;
            let raw = parsed.text.unwrap_or_default();
            // The glossary goes in the Whisper prompt instead of fuzzy-correcting
            // the transcript afterwards (phonetic matches could rewrite ordinary
            // words, e.g. "cloud" into a name on the list).
            Ok(crate::audio_toolkit::normalize_transcription_output(raw.trim()))
        })
    })
    .join()
    .map_err(|_| anyhow!("Groq transcription thread panicked"))??;

    log::info!(
        "Cloud transcription (Groq) completed in {:?}",
        started.elapsed()
    );
    Ok(Transcription {
        text,
        language: None,
    })
}

/// Gemini API key, kept alongside the Groq key so Riptide's single settings
/// file holds both. `GEMINI_API_KEY` in the environment is the fallback.
fn gemini_api_key(settings: &AppSettings) -> Option<String> {
    let from_settings = settings
        .post_process_api_keys
        .get("gemini")
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty());
    from_settings.or_else(|| {
        std::env::var("GEMINI_API_KEY")
            .ok()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
    })
}

/// Polish with Gemini when the Groq polish call fails, mirroring
/// `xhisper-gemini`'s fallback order (Groq gpt-oss-20b, then Gemini, then raw).
pub async fn polish_with_gemini(
    settings: &AppSettings,
    prompt: String,
    system_instruction: Option<String>,
) -> Result<String> {
    let api_key = gemini_api_key(settings)
        .ok_or_else(|| anyhow!("Gemini API key is not set"))?;
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{GEMINI_MODEL}:generateContent"
    );
    let mut body = serde_json::json!({
        "contents": [{ "parts": [{ "text": prompt }] }],
        "generationConfig": { "temperature": 0 }
    });
    if let Some(system) = system_instruction {
        body["systemInstruction"] = serde_json::json!({
            "parts": [{ "text": system }]
        });
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .context("Failed to create Gemini HTTP client")?;
    let response = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .await
        .context("Gemini polish request failed")?;
    let status = response.status();
    let response_body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        let snippet: String = response_body.chars().take(300).collect();
        return Err(anyhow!("Gemini polish failed ({}): {}", status, snippet));
    }
    let parsed: serde_json::Value = serde_json::from_str(&response_body)
        .context("Gemini polish returned an unexpected response")?;
    let text = parsed
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(anyhow!("Gemini polish returned no text"));
    }
    Ok(text)
}
