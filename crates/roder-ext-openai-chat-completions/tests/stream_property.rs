use std::collections::HashMap;

use roder_api::inference::{
    InferenceEvent, TokenUsage, ToolCallCompleted, ToolCallDelta, ToolCallStarted,
};
use roder_api::tool_schema::ToolNameMapper;
use roder_ext_openai_chat_completions::ChatStreamState;
use serde_json::json;

struct XorShift64(u64);

impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, max: usize) -> usize {
        (self.next() as usize) % max
    }
}

#[test]
fn live_tool_calls_emit_started_deltas_and_completed_before_finish() {
    let mut map = ToolNameMapper::default();
    map.register("run command", "run_command");
    let mut state = ChatStreamState::new(map);

    let e1 = state
        .push_chunk(
            b"data: {\"id\":\"c1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"run_command\",\"arguments\":\"{\\\"cmd\\\":\"}}]}}]}\n\n",
        )
        .unwrap();
    assert_eq!(
        e1,
        vec![
            InferenceEvent::ToolCallStarted(ToolCallStarted {
                id: "call_1".into(),
                name: "run command".into(),
            }),
            InferenceEvent::ToolCallDelta(ToolCallDelta {
                id: "call_1".into(),
                arguments_delta: "{\"cmd\":".into(),
            }),
        ]
    );

    let e2 = state
        .push_chunk(
            b"data: {\"id\":\"c1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"\",\"function\":{\"name\":\"\",\"arguments\":\"\\\"ls\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        )
        .unwrap();
    assert_eq!(
        e2,
        vec![
            InferenceEvent::ToolCallDelta(ToolCallDelta {
                id: "call_1".into(),
                arguments_delta: "\"ls\"}".into(),
            }),
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "call_1".into(),
                name: "run command".into(),
                arguments: "{\"cmd\":\"ls\"}".into(),
            }),
        ]
    );

    // finish() must not re-emit already completed tool calls.
    let tail = state.finish();
    assert!(
        !tail
            .iter()
            .any(|e| matches!(e, InferenceEvent::ToolCallCompleted(_)))
    );
}

#[test]
fn property_randomized_chunk_splits_preserve_interleaved_stream_invariants() {
    let mut rng = XorShift64(0xC0FF_EE42_1337_9001);
    let reasoning_parts = ["思考中…", " step 2 🚀", " café"];
    let content_parts = ["Hello ", "世界! ", "✨ done."];
    let tool_specs = [
        (
            0u64,
            "call_a",
            "read_file",
            "read file",
            ["{\"p", "\":\"α.rs\"}"],
        ),
        (
            1u64,
            "call_b",
            "write_file",
            "write/file",
            ["{\"x\":", "42}"],
        ),
        (
            2u64,
            "call_c",
            "apply_patch",
            "apply_patch",
            ["{\"d\":\"", "🎉\"}"],
        ),
    ];

    for trial in 0..64 {
        let sep = if trial % 2 == 0 { "\n\n" } else { "\r\n\r\n" };
        let mut frames: Vec<String> = Vec::new();
        let mut ri = 0;
        let mut ci = 0;
        let mut tool_stage = [0usize; 3];

        while ri < reasoning_parts.len()
            || ci < content_parts.len()
            || tool_stage.iter().any(|&s| s < 3)
        {
            match rng.range(5) {
                0 if ri < reasoning_parts.len() => {
                    let key = if trial % 3 == 0 {
                        "reasoning"
                    } else {
                        "reasoning_content"
                    };
                    let payload = json!({
                        "id": "resp-fuzz",
                        "choices": [{"delta": { key: reasoning_parts[ri] }}]
                    });
                    frames.push(format!("data: {payload}{sep}"));
                    ri += 1;
                }
                1 if ci < content_parts.len() => {
                    let payload = json!({
                        "id": "resp-fuzz",
                        "choices": [{"delta": { "content": content_parts[ci] }}]
                    });
                    frames.push(format!("data: {payload}{sep}"));
                    ci += 1;
                }
                _ => {
                    let idx = rng.range(3);
                    if tool_stage[idx] < 3 {
                        let (t_idx, id, api, _, args) = &tool_specs[idx];
                        let tc = match tool_stage[idx] {
                            0 => json!({
                                "index": t_idx,
                                "id": id,
                                "function": { "name": api, "arguments": "" }
                            }),
                            1 => json!({
                                "index": t_idx,
                                "function": { "arguments": args[0] }
                            }),
                            _ => json!({
                                "index": t_idx,
                                "function": { "arguments": args[1] }
                            }),
                        };
                        tool_stage[idx] += 1;
                        let payload = json!({
                            "id": "resp-fuzz",
                            "choices": [{"delta": { "tool_calls": [tc] }}]
                        });
                        frames.push(format!("data: {payload}{sep}"));
                    }
                }
            }
        }
        if trial % 4 != 0 {
            frames.push(format!(
                "data: {}{sep}",
                json!({
                    "id": "resp-fuzz",
                    "choices": [{"delta": {}, "finish_reason": "tool_calls"}]
                })
            ));
        }
        frames.push(format!(
            "data: {}{sep}",
            json!({
                "choices": [],
                "usage": {"prompt_tokens": 11, "completion_tokens": 22, "total_tokens": 33}
            })
        ));
        frames.push(format!(": keepalive comment{sep}data: [DONE]{sep}"));

        let wire = frames.concat().into_bytes();
        let mut map = ToolNameMapper::default();
        for &(_, _, api, canonical, _) in &tool_specs {
            map.register(canonical, api);
        }
        let mut state = ChatStreamState::new(map);
        let mut events = Vec::new();
        let mut pos = 0;
        while pos < wire.len() {
            let step = if trial == 0 { 1 } else { 1 + rng.range(37) };
            let end = (pos + step).min(wire.len());
            events.extend(state.push_chunk(&wire[pos..end]).unwrap());
            pos = end;
        }
        events.extend(state.finish());

        let mut got_reasoning = String::new();
        let mut got_content = String::new();
        let mut started: HashMap<String, String> = HashMap::new();
        let mut deltas: HashMap<String, String> = HashMap::new();
        let mut completed: HashMap<String, (String, String)> = HashMap::new();
        let mut usage = None;

        for event in events {
            match event {
                InferenceEvent::ReasoningDelta(d) => got_reasoning.push_str(&d.text),
                InferenceEvent::MessageDelta(d) => got_content.push_str(&d.text),
                InferenceEvent::ToolCallStarted(s) => {
                    assert!(started.insert(s.id.clone(), s.name).is_none());
                }
                InferenceEvent::ToolCallDelta(d) => {
                    assert!(started.contains_key(&d.id), "delta before start");
                    assert!(!completed.contains_key(&d.id), "delta after complete");
                    deltas.entry(d.id).or_default().push_str(&d.arguments_delta);
                }
                InferenceEvent::ToolCallCompleted(c) => {
                    assert_eq!(
                        started.get(&c.id).map(String::as_str),
                        Some(c.name.as_str())
                    );
                    assert!(
                        completed.insert(c.id, (c.name, c.arguments)).is_none(),
                        "duplicate ToolCallCompleted"
                    );
                }
                InferenceEvent::Usage(u) => usage = Some(u),
                _ => {}
            }
        }

        assert_eq!(got_reasoning, reasoning_parts.concat());
        assert_eq!(got_content, content_parts.concat());
        assert_eq!(usage, Some(TokenUsage::new(11, 22, 33)));
        for &(_, id, _, canonical, args) in &tool_specs {
            let expected_args = format!("{}{}", args[0], args[1]);
            assert_eq!(
                deltas.get(id).map(String::as_str),
                Some(expected_args.as_str())
            );
            assert_eq!(
                completed.get(id),
                Some(&(canonical.to_string(), expected_args))
            );
        }
    }
}

#[test]
fn malformed_and_done_frames_never_panic() {
    let mut state = ChatStreamState::new(ToolNameMapper::default());
    assert!(
        state
            .push_chunk(b": ping\n\ndata: [DONE]\n\n")
            .unwrap()
            .is_empty()
    );
    assert!(state.push_chunk(b"data: {not-json}\n\n").is_err());

    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_BABE);
    for _ in 0..32 {
        let mut s = ChatStreamState::new(ToolNameMapper::default());
        let len = 1 + rng.range(128);
        let bytes: Vec<u8> = (0..len).map(|_| (rng.next() & 0xff) as u8).collect();
        let _ = s.push_chunk(&bytes);
        let _ = s.finish();
    }
}
