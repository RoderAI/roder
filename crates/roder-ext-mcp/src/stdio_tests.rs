use super::*;

struct Requests {
    pending: Pending,
    replies: HashMap<i64, oneshot::Receiver<Reply>>,
}

/// Runs the reader over `output` with `ids` waiting, using a 200-byte limit.
async fn read(output: &[u8], ids: &[i64]) -> Requests {
    let pending: Pending = Arc::default();
    let mut replies = HashMap::new();
    for id in ids {
        let (tx, rx) = oneshot::channel();
        pending.lock().unwrap().insert(*id, tx);
        replies.insert(*id, rx);
    }
    read_stdout(
        output,
        pending.clone(),
        Arc::default(),
        Arc::new(Mutex::new(None)),
        200,
    )
    .await;
    Requests { pending, replies }
}

impl Requests {
    fn reply(&mut self, id: i64) -> Option<Reply> {
        self.replies.get_mut(&id).unwrap().try_recv().ok()
    }
}

#[tokio::test]
async fn invalid_bytes_cost_one_character_and_later_messages_still_arrive() {
    let mut output = b"log line \xff\n{\"id\":1,\"result\":{\"text\":\"a\xffb\"}}\n".to_vec();
    output.extend_from_slice(b"{\"id\":2,\"result\":{}}\n");
    let mut requests = read(&output, &[1, 2]).await;
    let first = requests.reply(1).unwrap().unwrap();
    assert_eq!(first["result"]["text"], "a\u{fffd}b");
    assert!(requests.reply(2).unwrap().is_ok());
    assert!(requests.pending.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_oversized_or_broken_answer_fails_only_its_own_request() {
    let huge = "x".repeat(500);
    let output = format!(
        "{{\"id\":1,\"result\":\"{huge}\"}}\n{{\"id\":3,\"result\":\n{{\"id\":2,\"result\":{{}}}}\n"
    );
    let mut requests = read(output.as_bytes(), &[1, 2, 3, 4]).await;
    let oversized = requests.reply(1).unwrap().unwrap_err();
    assert!(oversized.contains("over 200 bytes"), "{oversized}");
    assert_eq!(requests.reply(3).unwrap().unwrap_err(), "invalid JSON");
    assert!(requests.reply(2).unwrap().is_ok());
    assert!(requests.reply(4).is_none());
}

#[tokio::test]
async fn an_oversized_answer_without_a_readable_id_fails_a_lone_request() {
    let output = format!("{{\"result\":\"{}\",\"id\":7}}\n", "x".repeat(500));
    let mut requests = read(output.as_bytes(), &[7]).await;
    assert!(requests.reply(7).unwrap().is_err());

    // With several waiting there is no telling which, so none is blamed.
    let mut requests = read(output.as_bytes(), &[7, 8]).await;
    assert!(requests.reply(7).is_none());
    assert!(requests.reply(8).is_none());
}

#[tokio::test]
async fn oversized_log_lines_and_server_requests_fail_nothing() {
    let huge = "x".repeat(500);
    let output = format!("{huge}\n{{\"id\":1,\"method\":\"ping\",\"params\":\"{huge}\"}}\n");
    let mut requests = read(output.as_bytes(), &[1]).await;
    assert!(requests.reply(1).is_none());
}

#[tokio::test]
async fn stderr_survives_bad_bytes_and_endless_lines() {
    let mut output = b"bad \xff byte\n".to_vec();
    output.extend(std::iter::repeat_n(b'x', MAX_STDERR_LINE_BYTES * 3));
    output.extend_from_slice(b"\nlast\n");
    let tail = Arc::new(StdMutex::new(VecDeque::new()));
    read_stderr(output.as_slice(), tail.clone()).await;
    let tail = tail.lock().unwrap();
    assert_eq!(tail.len(), 3);
    assert_eq!(tail[0], "bad \u{fffd} byte");
    assert_eq!(tail[1].len(), MAX_STDERR_LINE_BYTES + '…'.len_utf8());
    assert_eq!(tail[2], "last");
}
