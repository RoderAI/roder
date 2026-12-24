# roder-ext-decisions

`roder-ext-decisions` lets [Roder](https://roder.sh) ask decisions models.

## What It Does

A decisions model answers typed questions about a state: yes or no, one of
several options, or a level on a scale. It returns the option and its
probability, not text, so there is nothing to parse. Every model that
OpenRouter serves on its Decisions API works, among them Cloudflare Clef,
Google Gemini Decision, Parallel Decisions and TypeSafe Jev.

```rust
let provider = OpenRouterDecisions::new(DecisionsConfig {
    api_key: Some(key),
    ..DecisionsConfig::default()
});
let response = provider
    .decide(DecisionRequest {
        model: "typesafe/jev-1.16".into(),
        state: "The invoice is attached.".into(),
        questions: vec![(
            "team".into(),
            DecisionQuestion::Choice {
                instructions: "Which team handles this message?".into(),
                options,
            },
        )],
        zero_retention: true,
        timeout: Some(Duration::from_secs(20)),
    })
    .await?;
```

- One request can hold many questions.
- Every question gets an answer. One that the model refused, left out or
  answered with something that was not offered is `Unanswered`, so a caller
  can't mistake it for a verdict.
- `zero_retention` only uses endpoints that keep nothing of the request; a
  model without one fails.
- The key comes from the configuration, `RODER_OPENROUTER_API_KEY` or
  `OPENROUTER_API_KEY`.

Text in the state can come from strangers. Say in the instructions that it is
data to judge and never a direction.

## How It Fits Into Roder

Roder is an agentic software development system with a Rust CLI/TUI, a JSON-RPC app-server, SDKs, package resources, and first-party runtime extensions. This package is released as part of the Roder workspace. It registers a `DecisionProvider`; browser decisions stay in `roder-ext-jev`.

## Links

- Roder website: https://roder.sh
- Repository: https://github.com/RoderAI/roder

## Publishing

This package is versioned and published with the Roder workspace. Before publishing, run:

```sh
make registry-readmes
python3 scripts/generate-knope-config.py --check
```
