use super::*;
use crate::remote::Action::*;
#[test]
fn ambiguous_core_send_is_neither_a_phone_disconnect_nor_a_definite_refusal() {
    let core = match parse(br#"{"type":"error","code":"unavailable","message":"opaque"}"#) {
        Err(error) => error,
        Ok(_) => panic!("expected an error reply"),
    };
    assert_eq!(core, Failure::CoreUnavailable);
    assert_ne!(core, Failure::Link);
    assert_ne!(core, Failure::Denied);
    assert!(core.send_delivery_uncertain());
    assert_eq!(core.label(), "Нет подтверждения от ядра Proteus");

    for (code, failure) in [
        ("busy", Failure::Busy),
        ("unauthorized", Failure::Denied),
        ("unsupported", Failure::Unsupported),
        ("future_code", Failure::Rejected),
    ] {
        let frame = serde_json::json!({"type":"error","code":code});
        let received = match parse(&serde_json::to_vec(&frame).unwrap()) {
            Err(error) => error,
            Ok(_) => panic!("expected an error reply"),
        };
        assert_eq!(received, failure);
        assert!(!received.send_delivery_uncertain());
    }
    assert!(Failure::Link.send_delivery_uncertain());
    assert!(Failure::Protocol.send_delivery_uncertain());
}

#[test]
fn codes_are_scoped_and_never_part_of_saved_identity() {
    let key = SecretKey::from_bytes(&[3; 32]).public();
    let code = "ab".repeat(32);
    let base = format!("proteus://pair?v=1&peer={key}&code={code}");
    for suffix in [
        "&v=1",
        "&other=1",
        "#secret",
        "&relay=https://localhost/",
        "&relay=https://evil.iroh.link.test/",
        "&relay=http://use.iroh.link/",
        "&relay=https://foo.iroh.link:8000/",
    ] {
        assert!(Ticket::parse(&format!("{base}{suffix}")).is_err());
    }
    let ticket =
        Ticket::parse(&format!("{base}&relay=https%3A%2F%2Ftest.iroh.network%2F")).unwrap();
    let saved = ticket.identity.encode();
    assert!(!saved.windows(64).any(|s| s == code.as_bytes()));
    let loaded = Identity::decode(&saved).unwrap();
    assert_eq!(loaded.peer, key);
    assert_eq!(&loaded.key[..], &ticket.identity.key[..]);
}
#[test]
fn controls_and_files_have_separate_budgets() {
    assert!(
        Query::Do(Send("界".repeat(11000), None))
            .encode("a")
            .is_err()
    );
    let upload = Arc::new(Upload {
        name: "test.txt".into(),
        bytes: vec![0, 10, 5],
    });
    let bytes = Query::Do(Send("a\nb".into(), Some(upload)))
        .encode("chat")
        .unwrap();
    assert!(bytes.ends_with(&[10, 0, 10, 5]));
    assert!(
        Query::Do(Set("permission_mode".into(), "any".into()))
            .encode("chat")
            .is_err()
    );
}
#[test]
fn split_and_coalesced_frames_are_checked_against_the_current_chat() {
    let row=b"{\"type\":\"state\",\"chat\":\"a\",\"messages\":[],\"title\":\"\",\"requests\":[],\"truncated\":false}\n";
    let mut f = Frames::default();
    let mut n = 0;
    let both = [b"{\"type\":\"ping\"}\n".as_slice(), row, row].concat();
    for chunk in both.chunks(16) {
        f.feed(chunk, "a", |_| {
            n += 1;
            Ok(())
        })
        .unwrap()
    }
    assert_eq!(n, 2);
    assert_eq!(f.feed(row, "b", |_| panic!()), Err(Failure::Protocol));
    assert_eq!(
        f.feed(&vec![1; MAX_FRAME + 1], "a", |_| panic!()),
        Err(Failure::TooLarge)
    );
}
#[test]
fn watch_releases_outlier_frame_scratch_only_after_small_frames_return() {
    const PING: &[u8] = b"{\"type\":\"ping\"}\n";
    let mut f = Frames::default();

    // A complete small line is borrowed from the current read.
    f.feed(PING, "a", |_| panic!("ping is not a state")).unwrap();
    assert_eq!(f.0.capacity(), 0);

    let text = "д".repeat(45_000);
    let messages: Vec<_> = (0..10)
        .map(|idx| serde_json::json!({
            "id": format!("row-{idx}"), "role": "assistant",
            "text": text, "streaming": false,
        }))
        .collect();
    let mut data = serde_json::to_vec(&serde_json::json!({
        "type": "state", "chat": "a", "title": "Test",
        "messages": messages, "requests": [], "truncated": false,
    }))
    .unwrap();
    data.push(b'\n');
    for _ in 0..2 {
        let mut seen = 0;
        for chunk in data.chunks(64 * 1024 - 1) {
            f.feed(chunk, "a", |state| {
                assert_eq!(state.messages.len(), 10);
                assert!(state.messages.iter().all(|row| row.text == text));
                seen += 1;
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(seen, 1);
        assert!(f.0.is_empty());
        assert!(f.0.capacity() >= data.len() - 1);
    }

    // A normal heartbeat after an outlier releases scratch but not the watch.
    f.feed(PING, "a", |_| panic!("ping is not a state")).unwrap();
    assert_eq!(f.0.capacity(), 0);
    for byte in PING {
        f.feed(&[*byte], "a", |_| panic!("ping is not a state"))
            .unwrap();
    }
    assert!(f.0.capacity() > 0);
    assert!(f.0.is_empty());
}

#[test]
#[ignore = "requires Desktop tests::android_interop, private direct address"]
fn desktop_interop() {
    let link = Zeroizing::new(
        std::fs::read_to_string(std::env::var("PROTEUS_TEST_PAIRING_FILE").unwrap()).unwrap(),
    );
    let ticket = Ticket::parse(&link).unwrap();
    let port = std::env::var("PROTEUS_TEST_DIRECT_ADDR")
        .unwrap()
        .strip_prefix("127.0.0.1:")
        .unwrap()
        .parse()
        .unwrap();
    let client = Link::connect(&ticket.identity, Some(&ticket.code), port).unwrap();
    let Reply::Chats { chats, folders } = client.query("", &Query::List).unwrap() else {
        panic!()
    };
    assert!(folders);
    let id = &chats[0].id;
    let query = |q| client.query(id, &q).unwrap();
    let act = |op| query(Query::Do(op));
    let Reply::Options { settings, .. } = query(Query::Options) else {
        panic!()
    };
    assert_eq!(settings[0].value, "Atlas");
    let stream = client.watch_stream().unwrap();
    Link::start_watch(&stream, id).unwrap();
    let mut frames = Frames::default();
    let mut until = |ready: fn(&State) -> bool| loop {
        let mut found = None;
        frames
            .feed(&stream.read().unwrap(), id, |s| {
                if ready(&s) {
                    found = Some(s)
                }
                Ok(())
            })
            .unwrap();
        if let Some(s) = found {
            break s;
        }
    };
    let idle = until(|s| s.run_id.is_none());
    let mut c = idle.older.unwrap();
    for n in [100, 1] {
        let Reply::History { page, .. } = query(Query::History(c)) else {
            panic!()
        };
        assert_eq!(page.messages.len(), n);
        if n > 1 {
            c = page.older.unwrap()
        } else {
            assert_eq!(page.messages[0].text, "Начало чата")
        }
    }
    let Reply::ToolDetail { detail, .. } =
        query(Query::Detail(Uuid::from_u128(15), "row-5".into()))
    else {
        panic!()
    };
    assert_eq!(detail.subject, "echo demo");
    let Reply::Options { settings, .. } = act(Set("model".into(), "Orion".into())) else {
        panic!()
    };
    assert_eq!(settings[0].value, "Orion");
    let file = Upload {
        name: "test.bin".into(),
        bytes: (0..137123).map(|i| i as u8).collect(),
    };
    act(Send("Проба".into(), Some(Arc::new(file))));
    until(|s| s.requests.len() == 2);
    act(Approve("a".into(), true));
    act(Answer(
        "q".into(),
        BTreeMap::from([("color".into(), vec!["Синий".into()])]),
    ));
    until(|s| s.requests.is_empty() && s.run_id.is_some());
    act(Send("Далее".into(), None));
    let active = until(|s| s.messages.len() == 3);
    act(Cancel(active.run_id.unwrap()));
    let done = until(|s| s.run_id.is_none());
    assert_eq!(done.messages[1].turn.as_ref().unwrap().tps, Some(24.8));
    assert_eq!(
        done.messages[1].turn.as_ref().unwrap().cached_input_tokens,
        Some(189)
    );
    stream.cancel();
    drop(stream);
    act(Forget);
}
