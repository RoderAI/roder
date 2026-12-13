//! Offline comparison. Include wire-to-domain conversion and allocation in both directions.
use std::hint::black_box;
use std::time::Instant;

use prost::Message;
use rkyv::{Archive, Deserialize, Serialize, rancor::Error};
use roder_api::inference::ToolCallCompleted;

use crate::{Outcome, State, checkpoint};

#[derive(Clone, Message, Archive, Serialize, Deserialize)]
struct Checkpoint {
    #[prost(uint32, tag = "1")]
    round: u32,
    #[prost(message, repeated, tag = "2")]
    pending: Vec<Call>,
    #[prost(string, repeated, tag = "3")]
    allowed: Vec<String>,
    #[prost(oneof = "End", tags = "4,5")]
    outcome: Option<End>,
}

#[derive(Clone, Message, Archive, Serialize, Deserialize)]
struct Call {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(string, tag = "2")]
    name: String,
    #[prost(string, tag = "3")]
    arguments: String,
}

#[derive(Clone, prost::Oneof, Archive, Serialize, Deserialize)]
enum End {
    #[prost(message, tag = "4")]
    Done(Done),
    #[prost(string, tag = "5")]
    Failed(String),
}

#[derive(Clone, Message, Archive, Serialize, Deserialize)]
struct Done {
    #[prost(string, tag = "1")]
    text: String,
    #[prost(string, tag = "2")]
    reason: String,
}

fn to_wire(s: &State) -> Checkpoint {
    Checkpoint {
        round: s.round,
        pending: s
            .pending
            .iter()
            .map(|c| Call {
                id: c.id.clone(),
                name: c.name.clone(),
                arguments: c.arguments.clone(),
            })
            .collect(),
        allowed: s.allowed.iter().cloned().collect(),
        outcome: s.outcome.clone().map(|outcome| match outcome {
            Outcome::Completed { text, reason } => End::Done(Done { text, reason }),
            Outcome::Failed(e) => End::Failed(e),
        }),
    }
}

fn protobuf(s: &State) -> Vec<u8> {
    to_wire(s).encode_to_vec()
}

fn from_protobuf(bytes: &[u8]) -> State {
    from_wire(Checkpoint::decode(bytes).unwrap())
}

fn archive(s: &State) -> Vec<u8> {
    rkyv::api::high::to_bytes_in::<_, Error>(&to_wire(s), Vec::new()).unwrap()
}

fn from_archive(bytes: &[u8]) -> State {
    from_wire(rkyv::from_bytes::<Checkpoint, Error>(bytes).unwrap())
}

// Borrow the next call without allocating the rest of the queue or tool set.
fn peek(bytes: &[u8]) -> Option<(&str, &str, &str)> {
    let state = rkyv::access::<ArchivedCheckpoint, Error>(bytes).unwrap();
    state.pending.first().map(|call| {
        (
            call.id.as_str(),
            call.name.as_str(),
            call.arguments.as_str(),
        )
    })
}

fn from_wire(wire: Checkpoint) -> State {
    State {
        round: wire.round,
        pending: wire
            .pending
            .into_iter()
            .map(|c| ToolCallCompleted {
                id: c.id,
                name: c.name,
                arguments: c.arguments,
            })
            .collect(),
        allowed: std::sync::Arc::new(wire.allowed.into_iter().collect()),
        outcome: wire.outcome.map(|end| match end {
            End::Done(Done { text, reason }) => Outcome::Completed { text, reason },
            End::Failed(e) => Outcome::Failed(e),
        }),
    }
}

fn cases() -> Vec<(&'static str, State)> {
    let idle = State {
        round: 0,
        pending: Default::default(),
        outcome: None,
        allowed: std::sync::Arc::new(["lookup".to_owned()].into()),
    };
    let mut tools = idle.clone();
    tools.round = 3;
    tools.allowed = std::sync::Arc::new((0..32).map(|n| format!("workspace_tool_{n}")).collect());
    for n in 0..8 {
        tools.pending.push_back(ToolCallCompleted {
            id: format!("call_{n}"),
            name: format!("workspace_tool_{n}"),
            arguments:
                serde_json::json!({"path":"src/lib.rs","content":"let s = \"hello\";\n".repeat(32)})
                    .to_string(),
        });
    }
    let mut done = idle.clone();
    done.round = 4;
    done.outcome = Some(Outcome::Completed {
        text: "result: \"ok\"\n".repeat(1024),
        reason: "stop".into(),
    });
    let mut failed = idle.clone();
    failed.outcome = Some(Outcome::Failed("timeout".into()));
    vec![
        ("idle", idle),
        ("tools", tools),
        ("done", done),
        ("failed", failed),
    ]
}

#[test]
fn persisted_v1_layout() {
    // Fixed bytes, not generated with the codec under test. One allowlisted
    // tool avoids depending on HashSet iteration order.
    for wire in [
        &b"\x10\x00\x00\x00\x01\x06lookup"[..],
        b"\x11\x01\x01\x01a\x06lookup\x02{}\x00\x01\x06lookup",
        b"\x10\x02\x00\x01\x00\x05found\x04stop\x01\x06lookup",
        b"\x10\x02\x00\x01\x01\x04oops\x01\x06lookup",
    ] {
        let state = checkpoint::decode(wire).unwrap();
        assert_eq!(checkpoint::encode(&state).unwrap(), wire);
        assert!(state.allowed.contains("lookup"));
        if let Some(call) = state.pending.front() {
            assert_eq!(
                (&*call.id, &*call.name, &*call.arguments),
                ("a", "lookup", "{}")
            );
        }
        if let Some(Outcome::Completed { text, reason }) = state.outcome {
            assert_eq!((text.as_str(), reason.as_str()), ("found", "stop"));
        }
    }
}

#[test]
fn codec_round_trips() {
    for (_, state) in cases() {
        assert_eq!(state, from_protobuf(&protobuf(&state)));
        let mut buffer = vec![0];
        buffer.extend(archive(&state));
        let bytes = &buffer[1..];
        assert_eq!(state, from_archive(bytes));
        assert_eq!(
            peek(bytes),
            state.pending.front().map(|call| {
                (
                    call.id.as_str(),
                    call.name.as_str(),
                    call.arguments.as_str(),
                )
            })
        );
        assert!(rkyv::access::<ArchivedCheckpoint, Error>(&bytes[..1]).is_err());
        let bytes = checkpoint::encode(&state).unwrap();
        assert_eq!(state, checkpoint::decode(&bytes).unwrap());
        assert_eq!(
            state,
            checkpoint::decode(&serde_json::to_vec(&state).unwrap()).unwrap()
        );
        assert!(checkpoint::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut corrupt = bytes.clone();
        corrupt[0] ^= 1;
        assert!(checkpoint::decode(&corrupt).is_err());
        corrupt[0] = 0x20;
        assert!(checkpoint::decode(&corrupt).is_err());
        corrupt = bytes;
        corrupt.push(0);
        assert!(checkpoint::decode(&corrupt).is_err());
    }
}

fn median<T>(iterations: u32, mut run: impl FnMut() -> T) -> u128 {
    let mut times = [0; 7];
    for ns in &mut times {
        let start = Instant::now();
        for _ in 0..iterations {
            black_box(run());
        }
        *ns = start.elapsed().as_nanos() / u128::from(iterations);
    }
    times.sort_unstable();
    times[3]
}

#[test]
#[ignore = "release microbenchmark"]
fn compare_codecs() {
    type Codec = (&'static str, fn(&State) -> Vec<u8>, fn(&[u8]) -> State);
    let codecs: [Codec; 3] = [
        ("protobuf", protobuf, from_protobuf),
        ("rkyv", archive, from_archive),
        (
            "postcard",
            |s| checkpoint::encode(s).unwrap(),
            |b| checkpoint::decode(b).unwrap(),
        ),
    ];
    println!("case codec bytes encode_ns decode_ns");
    for (name, state) in cases() {
        let n = if state.pending.is_empty() && state.outcome.is_none() {
            50_000
        } else {
            2_000
        };
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(state, serde_json::from_str::<State>(&json).unwrap());
        let enc = median(n, || serde_json::to_string(black_box(&state)).unwrap());
        let dec = median(n, || {
            serde_json::from_str::<State>(black_box(&json)).unwrap()
        });
        println!("{name} json {} {enc} {dec}", json.len());
        for (codec, encode, decode) in codecs {
            let bytes = encode(&state);
            assert_eq!(state, decode(&bytes));
            let enc = median(n, || encode(black_box(&state)));
            let dec = median(n, || decode(black_box(&bytes)));
            println!("{name} {codec} {} {enc} {dec}", bytes.len());
        }
        let bytes = archive(&state);
        let read = median(n, || peek(black_box(&bytes)));
        println!("{name} rkyv_checked_peek_ns {read}");
    }
}
