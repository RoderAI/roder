use roder_api::inference::{InferenceEvent, ToolCallCompleted};
use roder_api::sse::SseDecoder;
use roder_api::tools::ToolSpec;
use serde_json::json;

use crate::sse::AnthropicStreamState;

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn gen_bool(&mut self) -> bool {
        self.next_u64() & 1 == 1
    }
}

fn decode_with_random_chunks(
    payload: &[u8],
    tools: Vec<ToolSpec>,
    rng: &mut XorShift64,
) -> (Vec<InferenceEvent>, bool) {
    let mut decoder = SseDecoder::new();
    let mut state = AnthropicStreamState::new(tools);
    let mut events = Vec::new();
    let mut cursor = 0usize;
    while cursor < payload.len() {
        let step = 1 + rng.gen_range(19);
        let end = (cursor + step).min(payload.len());
        for frame in decoder.push(&payload[cursor..end]) {
            events.extend(state.push_sse_frame(&frame).unwrap());
        }
        cursor = end;
    }
    if let Some(frame) = decoder.finish() {
        events.extend(state.push_sse_frame(&frame).unwrap());
    }
    (events, state.is_terminal())
}

fn split_utf8_randomly(text: &str, rng: &mut XorShift64) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut pieces = Vec::new();
    let mut idx = 0;
    while idx < chars.len() {
        let take = 1 + rng.gen_range(5);
        let end = (idx + take).min(chars.len());
        pieces.push(chars[idx..end].iter().collect());
        idx = end;
    }
    pieces
}

#[test]
fn fuzz_chunk_split_invariance_and_block_reconstruction() {
    let text_corpus = [
        "Hello, world!",
        "héllo 🦀 wörld — café",
        "日本語のテストと絵文字🚀✨",
        "line1\nline2\t\"quoted\"\\slash",
    ];
    let thinking_corpus = [
        "Analyzing requirements...",
        "考虑边界情况 🤔",
        "step 1 -> step 2",
    ];
    let tool_specs = vec![
        ToolSpec {
            name: "shell".to_string(),
            description: "Run shell".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "discovery.read".to_string(),
            description: "Read discovery".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
    ];

    let mut rng = XorShift64::new(0x5EED_A474_0B1C_CAFE);
    for case in 0..64 {
        let delim = if rng.gen_bool() { "\r\n\r\n" } else { "\n\n" };
        let line_sep = if delim.starts_with('\r') {
            "\r\n"
        } else {
            "\n"
        };
        let expected_text = text_corpus[rng.gen_range(text_corpus.len())];
        let expected_thinking = thinking_corpus[rng.gen_range(thinking_corpus.len())];
        let dotted_tool = rng.gen_bool();
        let (wire_tool, canonical_tool) = if dotted_tool {
            ("discovery__read", "discovery.read")
        } else {
            ("shell", "shell")
        };
        let tool_args = json!({ "case": case, "note": expected_text }).to_string();
        let close_blocks_explicitly = rng.gen_bool();

        let mut frames = vec![
            format!(
                "event: message_start{line_sep}data: {}",
                json!({
                    "type": "message_start",
                    "message": {
                        "id": format!("msg_{case}"),
                        "type": "message",
                        "role": "assistant",
                        "content": [],
                        "usage": { "input_tokens": 10 + case, "output_tokens": 1 }
                    }
                })
            ),
            format!(
                "data: {}",
                json!({
                    "type": "content_block_start",
                    "index": 0,
                    "content_block": { "type": "thinking", "thinking": "" }
                })
            ),
        ];

        for piece in split_utf8_randomly(expected_thinking, &mut rng) {
            if rng.gen_bool() {
                frames.push(": keepalive comment".to_string());
            }
            frames.push(format!(
                "data: {}",
                json!({
                    "type": "content_block_delta",
                    "index": 0,
                    "delta": { "type": "thinking_delta", "thinking": piece }
                })
            ));
        }
        frames.push(format!(
            "data: {}",
            json!({
                "type": "content_block_delta",
                "index": 0,
                "delta": { "type": "signature_delta", "signature": "sig_part_1" }
            })
        ));
        frames.push(format!(
            "data: {}",
            json!({
                "type": "content_block_delta",
                "index": 0,
                "delta": { "type": "signature_delta", "signature": "_part_2" }
            })
        ));
        if close_blocks_explicitly {
            frames.push(format!(
                "data: {}",
                json!({ "type": "content_block_stop", "index": 0 })
            ));
        }

        frames.push(format!(
            "data: {}",
            json!({
                "type": "content_block_start",
                "index": 1,
                "content_block": { "type": "text", "text": "" }
            })
        ));
        for piece in split_utf8_randomly(expected_text, &mut rng) {
            if rng.gen_range(4) == 0 {
                frames.push("event: ping\ndata: {\"type\":\"ping\"}".to_string());
            }
            frames.push(format!(
                "data: {}",
                json!({
                    "type": "content_block_delta",
                    "index": 1,
                    "delta": { "type": "text_delta", "text": piece }
                })
            ));
        }
        if close_blocks_explicitly {
            frames.push(format!(
                "data: {}",
                json!({ "type": "content_block_stop", "index": 1 })
            ));
        }

        frames.push(format!(
            "data: {}",
            json!({
                "type": "content_block_start",
                "index": 2,
                "content_block": {
                    "type": "tool_use",
                    "id": format!("toolu_{case}"),
                    "name": wire_tool,
                    "input": {}
                }
            })
        ));
        for piece in split_utf8_randomly(&tool_args, &mut rng) {
            frames.push(format!(
                "data: {}",
                json!({
                    "type": "content_block_delta",
                    "index": 2,
                    "delta": { "type": "input_json_delta", "partial_json": piece }
                })
            ));
        }
        if close_blocks_explicitly {
            frames.push(format!(
                "data: {}",
                json!({ "type": "content_block_stop", "index": 2 })
            ));
        }

        // Unknown event should always be ignored cleanly.
        frames.push(format!(
            "event: future_extension{line_sep}data: {{\"type\":\"future_extension\",\"n\":{case}}}"
        ));
        frames.push(format!(
            "data: {}",
            json!({
                "type": "message_delta",
                "delta": { "stop_reason": "tool_use" },
                "usage": { "output_tokens": 5 + case }
            })
        ));
        frames.push(format!("data: {}", json!({ "type": "message_stop" })));

        let wire = frames
            .iter()
            .map(|frame| format!("{frame}{delim}"))
            .collect::<String>();

        let (events, terminal) =
            decode_with_random_chunks(wire.as_bytes(), tool_specs.clone(), &mut rng);
        assert!(terminal, "case {case} should be terminal");

        let reconstructed_text: String = events
            .iter()
            .filter_map(|ev| match ev {
                InferenceEvent::MessageDelta(d) => Some(d.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(reconstructed_text, expected_text, "case {case} text");

        let reconstructed_thinking: String = events
            .iter()
            .filter_map(|ev| match ev {
                InferenceEvent::ReasoningDelta(d) => Some(d.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            reconstructed_thinking, expected_thinking,
            "case {case} thinking"
        );

        let completed_tools: Vec<&ToolCallCompleted> = events
            .iter()
            .filter_map(|ev| match ev {
                InferenceEvent::ToolCallCompleted(call) => Some(call),
                _ => None,
            })
            .collect();
        assert_eq!(completed_tools.len(), 1, "case {case} tool count");
        assert_eq!(completed_tools[0].id, format!("toolu_{case}"));
        assert_eq!(completed_tools[0].name, canonical_tool);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&completed_tools[0].arguments).unwrap(),
            serde_json::from_str::<serde_json::Value>(&tool_args).unwrap()
        );

        let completed_count = events
            .iter()
            .filter(|ev| matches!(ev, InferenceEvent::Completed(_)))
            .count();
        assert_eq!(
            completed_count, 1,
            "case {case} must emit exactly one Completed"
        );
    }
}

#[test]
fn fuzz_arbitrary_valid_and_malformed_frames_never_panic() {
    let mut rng = XorShift64::new(0xBAD_F00D_1234_5678);
    let fragments = [
        "data: {\"type\":\"ping\"}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":99,\"delta\":{\"type\":\"text_delta\",\"text\":\"orphan\"}}\n\n",
        "data: {\"type\":\"content_block_stop\",\"index\":42}\n\n",
        "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"busy\"}}\n\n",
        "data: {not-valid-json\n\n",
        ": comment only\n\n",
        "event: unknown\ndata: {}\n\n",
        "data: [DONE]\n\n",
    ];

    for _ in 0..48 {
        let mut decoder = SseDecoder::new();
        let mut state = AnthropicStreamState::new(Vec::new());
        let mut raw = String::new();
        let count = 1 + rng.gen_range(8);
        for _ in 0..count {
            raw.push_str(fragments[rng.gen_range(fragments.len())]);
        }
        let mut cursor = 0;
        let bytes = raw.as_bytes();
        while cursor < bytes.len() {
            let end = (cursor + 1 + rng.gen_range(11)).min(bytes.len());
            for frame in decoder.push(&bytes[cursor..end]) {
                let _ = state.push_sse_frame(&frame);
            }
            cursor = end;
        }
        if let Some(frame) = decoder.finish() {
            let _ = state.push_sse_frame(&frame);
        }
    }
}
