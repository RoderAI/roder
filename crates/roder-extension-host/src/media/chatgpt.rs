use roder_api::inference::ProviderAuthType;
use roder_api::speech::{
    SpeechCapabilities, SpeechModelDescriptor, SpeechProviderContext, SpeechProviderMetadata,
    SpeechTranscriber, SpeechTranscriptionRequest, SpeechTranscriptionResult,
};

pub(super) struct ChatGptSpeech;
const MODEL: &str = "chatgpt-transcribe";

#[async_trait::async_trait]
impl SpeechTranscriber for ChatGptSpeech {
    fn id(&self) -> String {
        "chatgpt-speech".into()
    }

    fn capabilities(&self) -> SpeechCapabilities {
        SpeechCapabilities {
            batch: true,
            ..Default::default()
        }
    }

    fn metadata(&self) -> SpeechProviderMetadata {
        SpeechProviderMetadata {
            name: "ChatGPT".into(),
            description: Some("Dictation using your ChatGPT sign-in".into()),
            auth_type: ProviderAuthType::OAuth,
            auth_label: Some("ChatGPT".into()),
            auth_configured: Some(roder_codex_auth::Store::new().has_tokens()),
            recommended: true,
            sort_order: 5,
        }
    }

    async fn list_models(
        &self,
        _: SpeechProviderContext<'_>,
    ) -> anyhow::Result<Vec<SpeechModelDescriptor>> {
        Ok(vec![SpeechModelDescriptor {
            id: MODEL.into(),
            name: "ChatGPT Dictation".into(),
            description: None,
            capabilities: self.capabilities(),
        }])
    }

    async fn transcribe(
        &self,
        _: SpeechProviderContext<'_>,
        request: SpeechTranscriptionRequest,
    ) -> anyhow::Result<SpeechTranscriptionResult> {
        anyhow::ensure!(
            request.model == MODEL && !request.diarization,
            "Unsupported ChatGPT dictation options"
        );
        let (token, account) = roder_codex_auth::access_token()
            .await?
            .ok_or_else(|| anyhow::anyhow!("Sign in to ChatGPT to use dictation"))?;
        let response = upload(
            &token,
            account.as_deref(),
            &request.audio.mime_type,
            request.audio.bytes,
        )?
        .send()
        .await?;
        let status = response.status();
        anyhow::ensure!(status.is_success(), "ChatGPT dictation failed ({status})");
        #[derive(serde::Deserialize)]
        struct Transcript {
            text: String,
        }
        let transcript = response.json::<Transcript>().await?;
        Ok(SpeechTranscriptionResult {
            text: transcript.text,
            language: None,
            duration_millis: None,
            segments: vec![],
            provider_response_id: None,
            metadata: serde_json::json!({}),
        })
    }
}

fn upload(
    token: &str,
    account: Option<&str>,
    mime: &str,
    audio: Vec<u8>,
) -> anyhow::Result<reqwest::RequestBuilder> {
    let extension = match mime {
        "audio/wav" => "wav",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/webm" => "webm",
        "audio/ogg" => "ogg",
        _ => anyhow::bail!("Unsupported ChatGPT dictation format: {mime}"),
    };
    let file = reqwest::multipart::Part::bytes(audio)
        .file_name(format!("audio.{extension}"))
        .mime_str(mime)?;
    // Codex uses a file-only form, not the OpenAI API's model-based endpoint.
    let mut request = reqwest::Client::builder()
        .user_agent(concat!("roder/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(90))
        .build()?
        .post("https://chatgpt.com/backend-api/transcribe")
        .header("originator", "roder")
        .bearer_auth(token)
        .multipart(reqwest::multipart::Form::new().part("file", file));
    if let Some(id) = account {
        request = request.header("ChatGPT-Account-Id", id);
    }
    Ok(request)
}

#[test]
fn dictation_uses_chatgpt_account_not_api_base() {
    let request = upload("test", Some("account"), "audio/wav", vec![1])
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(
        request.url().as_str(),
        "https://chatgpt.com/backend-api/transcribe"
    );
    assert_eq!(request.headers()["authorization"], "Bearer test");
    assert_eq!(request.headers()["chatgpt-account-id"], "account");
    assert!(
        request.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("multipart/form-data;")
    );
}
