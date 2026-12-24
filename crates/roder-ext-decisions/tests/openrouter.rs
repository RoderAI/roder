use std::sync::{Arc, Mutex};
use std::time::Duration;

use roder_api::decisions::{
    DecisionAnswer, DecisionOption, DecisionProvider, DecisionQuestion, DecisionRequest,
    DecisionResponse,
};
use roder_api::extension::{ExtensionRegistryBuilder, ProvidedService, RoderExtension};
use roder_api::reliability::ReliabilityRequestPolicy;
use roder_ext_decisions::{DecisionsConfig, DecisionsExtension, OpenRouterDecisions};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Answers each connection with the next reply, and keeps what was asked.
struct Server {
    url: String,
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Server {
    async fn start(replies: Vec<(u16, String)>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/api/v1/", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        tokio::spawn(async move {
            for (status, reply) in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = read_request(&mut stream).await;
                seen.lock().unwrap().push(request);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n",
                    reply.len()
                );
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        Self { url, requests }
    }

    fn provider(&self) -> OpenRouterDecisions {
        OpenRouterDecisions::new(DecisionsConfig {
            api_key: Some(" test-key ".into()),
            base_url: Some(self.url.clone()),
            retry: ReliabilityRequestPolicy {
                provider_retry_initial_backoff_ms: 1,
                ..ReliabilityRequestPolicy::default()
            },
        })
    }

    fn requests(&self) -> Vec<(String, Value)> {
        self.requests.lock().unwrap().clone()
    }
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> (String, Value) {
    let mut read = Vec::new();
    loop {
        let mut part = [0; 4096];
        let count = stream.read(&mut part).await.unwrap();
        assert!(count > 0, "the request ended early");
        read.extend_from_slice(&part[..count]);
        let text = String::from_utf8_lossy(&read);
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        if let Ok(body) = serde_json::from_str(body) {
            return (head.to_string(), body);
        }
    }
}

fn choice() -> DecisionQuestion {
    let option = |key: &str| DecisionOption {
        key: key.into(),
        description: format!("Mail about {key}"),
    };
    DecisionQuestion::Choice {
        instructions: "Which one?".into(),
        options: vec![option("work"), option("family")],
    }
}

fn request(questions: Vec<(&str, DecisionQuestion)>) -> DecisionRequest {
    DecisionRequest {
        model: "typesafe/jev-1.16".into(),
        state: json!({ "mail": "Hello" }),
        questions: questions
            .into_iter()
            .map(|(key, question)| (key.to_string(), question))
            .collect(),
        zero_retention: false,
        timeout: Some(Duration::from_secs(5)),
    }
}

async fn answers(questions: Vec<(&str, DecisionQuestion)>, answers: Value) -> DecisionResponse {
    let server = Server::start(vec![(200, json!({ "answers": answers }).to_string())]).await;
    server.provider().decide(request(questions)).await.unwrap()
}

fn reason(answer: &DecisionAnswer) -> &str {
    match answer {
        DecisionAnswer::Unanswered { reason } => reason,
        other => panic!("answered: {other:?}"),
    }
}

#[tokio::test]
async fn asks_every_kind_of_question_and_reads_the_answers() {
    let reply = json!({
        "id": "gen-1",
        "model": "typesafe/jev-1.16-20261201",
        "answers": {
            "folder": {
                "type": "choice", "choice": "family", "confidence": 0.9,
                "probabilities": { "work": 0.1, "family": 0.9 }
            },
            "urgent": { "type": "noul", "noul": 0.25, "confidence": 0.7 },
            "tone": { "type": "score", "score": 1.5, "probabilities": { "0": 0.5 } }
        },
        "usage": {
            "input_tokens": 120, "output_tokens": 3, "cost": 0.0000025,
            "input_tokens_details": { "cached_tokens": 100 }
        }
    });
    let server = Server::start(vec![(200, reply.to_string())]).await;
    let response = server
        .provider()
        .decide(request(vec![
            ("folder", choice()),
            (
                "urgent",
                DecisionQuestion::YesNo {
                    instructions: "Is it urgent?".into(),
                },
            ),
            (
                "tone",
                DecisionQuestion::Score {
                    instructions: "How friendly?".into(),
                    levels: vec!["cold".into(), "neutral".into(), "warm".into()],
                },
            ),
        ]))
        .await
        .unwrap();

    let (head, body) = server.requests().remove(0);
    assert!(head.starts_with("POST /api/v1/decisions "), "{head}");
    assert!(
        head.to_lowercase()
            .contains("authorization: bearer test-key\r\n"),
        "{head}"
    );
    assert_eq!(
        body,
        json!({
            "model": "typesafe/jev-1.16",
            "state": { "mail": "Hello" },
            "questions": {
                "folder": {
                    "type": "choice", "instructions": "Which one?",
                    "criteria": { "work": "Mail about work", "family": "Mail about family" }
                },
                "urgent": { "type": "noul", "instructions": "Is it urgent?" },
                "tone": {
                    "type": "score", "instructions": "How friendly?",
                    "criteria": ["cold", "neutral", "warm"]
                }
            }
        })
    );
    assert_eq!(response.model, "typesafe/jev-1.16-20261201");
    assert_eq!(
        response.answers["folder"],
        DecisionAnswer::Choice {
            choice: "family".into(),
            confidence: Some(0.9),
            probabilities: [("work".into(), 0.1), ("family".into(), 0.9)].into(),
        }
    );
    assert_eq!(
        response.answers["urgent"],
        DecisionAnswer::YesNo { probability: 0.25 }
    );
    assert_eq!(
        response.answers["tone"],
        DecisionAnswer::Score {
            score: 1.5,
            confidence: None
        }
    );
    let usage = response.usage;
    assert_eq!(
        (
            usage.input_tokens,
            usage.cached_input_tokens,
            usage.output_tokens
        ),
        (120, 100, 3)
    );
    assert_eq!(usage.cost_usd, Some(0.0000025));
}

#[tokio::test]
async fn what_is_not_an_answer_is_unanswered() {
    let questions = [
        "refused", "missing", "invented", "mistyped", "garbled", "good",
    ];
    let response = answers(
        questions.iter().map(|key| (*key, choice())).collect(),
        json!({
            "refused": { "type": "refusal" },
            "invented": { "type": "choice", "choice": "spam" },
            "mistyped": { "type": "noul", "noul": 1.0 },
            "garbled": "work",
            "good": { "type": "choice", "choice": "work", "probabilities": null }
        }),
    )
    .await;
    assert_eq!(response.answers.len(), questions.len());
    assert!(reason(&response.answers["refused"]).contains("refused"));
    assert!(reason(&response.answers["missing"]).contains("left the question out"));
    assert!(reason(&response.answers["invented"]).contains("not offered"));
    assert!(reason(&response.answers["mistyped"]).contains("does not fit"));
    assert!(reason(&response.answers["garbled"]).contains("can't be read"));
    assert!(matches!(
        &response.answers["good"],
        DecisionAnswer::Choice { choice, .. } if choice == "work"
    ));
}

#[tokio::test]
async fn zero_retention_is_asked_of_openrouter() {
    let server = Server::start(vec![(200, r#"{"answers":{}}"#.into())]).await;
    let mut private = request(vec![("folder", choice())]);
    private.zero_retention = true;
    server.provider().decide(private).await.unwrap();
    assert_eq!(
        server.requests()[0].1["provider"],
        json!({ "zdr": true, "data_collection": "deny" })
    );
}

#[tokio::test]
async fn a_busy_service_is_asked_again_and_a_wrong_request_is_not() {
    let server = Server::start(vec![
        (503, "{}".into()),
        (
            200,
            r#"{"answers":{"folder":{"type":"choice","choice":"work"}}}"#.into(),
        ),
    ])
    .await;
    let asked = || request(vec![("folder", choice())]);
    server.provider().decide(asked()).await.unwrap();
    assert_eq!(server.requests().len(), 2);

    let refusal = r#"{"error":{"message":"bad key test-key"}}"#;
    let server = Server::start(vec![(401, refusal.into()), (200, "{}".into())]).await;
    let error = server.provider().decide(asked()).await.unwrap_err();
    assert_eq!(server.requests().len(), 1);
    assert!(!error.to_string().contains("test-key"), "{error}");
}

#[tokio::test]
async fn a_request_that_can_not_be_right_is_not_sent() {
    let empty = DecisionQuestion::Choice {
        instructions: String::new(),
        options: Vec::new(),
    };
    let mut twice = choice();
    if let DecisionQuestion::Choice { options, .. } = &mut twice {
        options.push(options[0].clone());
    }
    let long = "k".repeat(65);
    let provider = OpenRouterDecisions::new(DecisionsConfig {
        api_key: Some("k".into()),
        base_url: Some("http://127.0.0.1:1".into()),
        ..DecisionsConfig::default()
    });
    for (questions, problem) in [
        (vec![], "no question"),
        (vec![("a b", choice())], "question key"),
        (vec![(long.as_str(), choice())], "question key"),
        (vec![("a", choice()), ("a", choice())], "used twice"),
        (vec![("a", empty)], "no options"),
        (vec![("a", twice)], "option twice"),
    ] {
        let error = provider.decide(request(questions)).await.unwrap_err();
        assert!(error.to_string().contains(problem), "{error}");
    }
}

#[test]
fn the_extension_registers_what_its_manifest_promises() {
    let extension = DecisionsExtension::new(DecisionsConfig::default());
    assert_eq!(
        extension.manifest().provides,
        vec![ProvidedService::DecisionProvider("openrouter".into())]
    );
    let mut builder = ExtensionRegistryBuilder::default();
    builder.install(extension).unwrap();
    let registry = builder.build().unwrap();
    assert_eq!(registry.decision_providers[0].descriptor().id, "openrouter");
}

/// `OPENROUTER_API_KEY=… cargo test -p roder-ext-decisions -- --ignored`
#[tokio::test]
#[ignore = "asks OpenRouter, which costs money"]
async fn live_choice() {
    let provider = OpenRouterDecisions::new(DecisionsConfig::default());
    let mut asked = request(vec![("folder", choice())]);
    asked.state = "Mum asks when you come home for dinner.".into();
    let response = provider.decide(asked).await.unwrap();
    assert!(matches!(
        &response.answers["folder"],
        DecisionAnswer::Choice { choice, .. } if choice == "family"
    ));
}
