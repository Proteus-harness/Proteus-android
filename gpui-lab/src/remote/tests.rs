use super::*;
use crate::remote::Action::*;

mod parity;

#[test]
fn unary_replies_read_in_place_and_still_require_eof() {
    const JSON: &[u8] = b"{\"type\":\"ok\"}\n";
    let mut first = None;
    let mut calls = 0;
    let bytes = read_rpc_bytes(|buffer| {
        calls += 1;
        if first.is_none() {
            first = Some(buffer.as_ptr());
            buffer[..JSON.len()].copy_from_slice(JSON);
            Ok(JSON.len())
        } else {
            Ok(0)
        }
    }).unwrap();
    assert_eq!(calls, 2);
    assert_eq!(bytes, JSON);
    assert_eq!(first, Some(bytes.as_ptr()));
}

#[test]
fn exact_large_unary_reply_does_not_double_storage_just_to_check_eof() {
    let size = 2 * 1024 * 1024;
    let mut position = 0;
    let bytes = read_rpc_bytes(|buffer| {
        let count = buffer.len().min(READ_BUFFER_BYTES).min(size - position);
        for (offset, byte) in buffer[..count].iter_mut().enumerate() {
            *byte = (position + offset) as u8;
        }
        position += count;
        Ok(count)
    }).unwrap();
    assert_eq!(bytes.len(), size);
    assert!(bytes.iter().enumerate().all(|(position, &byte)| byte == position as u8));
    assert_eq!(bytes.capacity(), size, "EOF probe grew an already complete response");
}

#[test]
fn unary_reply_limit_counts_all_chunks_and_preserves_io_failures() {
    for size in [0, READ_BUFFER_BYTES + 23, 2 * 1024 * 1024 + 1, MAX_FRAME, MAX_FRAME + 1] {
        let mut remaining = size;
        let received = read_rpc_bytes(|buffer| {
            let count = buffer.len().min(remaining).min(32749);
            buffer[..count].fill(b'x');
            remaining -= count;
            Ok(count)
        });
        if size > MAX_FRAME {
            assert_eq!(received, Err(Failure::TooLarge));
        } else {
            let bytes = received.unwrap();
            assert_eq!(bytes.len(), size);
            assert!(bytes.iter().all(|&b| b == b'x'));
        }
        assert_eq!(remaining, 0);
    }
    assert_eq!(read_rpc_bytes(|_| Err(Failure::Link)), Err(Failure::Link));
}

#[test]
fn small_unary_reply_keeps_real_eof_fragmentation_and_limit() {
    fn read(size: usize, chunk: usize) -> Result<SmallReplyBytes> {
        let mut delivered = 0;
        read_small_rpc_bytes(|out| {
            let count = out.len().min(chunk).min(size - delivered);
            for (i, dst) in out[..count].iter_mut().enumerate() {
                *dst = (delivered + i) as u8;
            }
            delivered += count;
            Ok(count)
        })
    }
    for (size, chunk) in [
        (0, 1),
        (14, 3),
        (INLINE_REPLY_BYTES - 1, 17),
        (INLINE_REPLY_BYTES, 47),
        (INLINE_REPLY_BYTES + 1, 50),
        (READ_BUFFER_BYTES + 11, 4096),
        (MAX_FRAME, READ_BUFFER_BYTES),
    ] {
        let bytes = read(size, chunk).unwrap();
        assert_eq!(bytes.len(), size);
        assert!(bytes.iter().enumerate().all(|(i, &value)| value == i as u8));
        assert_eq!(matches!(bytes, SmallReplyBytes::Inline { .. }), size <= INLINE_REPLY_BYTES);
    }
    assert!(matches!(read(MAX_FRAME + 1, READ_BUFFER_BYTES), Err(Failure::TooLarge)));
    let mut sent_full = false;
    let result = read_small_rpc_bytes(|buffer| {
        if sent_full { Err(Failure::Link) } else {
            sent_full = true;
            assert_eq!(buffer.len(), INLINE_REPLY_BYTES + 1);
            Ok(INLINE_REPLY_BYTES)
        }
    });
    assert!(matches!(result, Err(Failure::Link)), "full inline reply skipped the EOF/transport check");
}

#[test]
fn small_reply_policy_keeps_catalog_commands_and_foreground_validation() {
    for q in [
        Query::Do(Send("reply".into(), None)),
        Query::Do(Approve("approval".into(), true)),
        Query::Do(Answer("form".into(), BTreeMap::new())),
        Query::Do(Cancel("turn".into())),
        Query::Do(Queue(Uuid::from_u128(3), crate::wire::QueueOp::Discard)),
        Query::Do(New(None)),
        Query::Do(Forget),
    ] {
        assert!(q.expects_small_reply());
    }
    for q in [
        Query::Options,
        Query::List,
        Query::Folders(None),
        Query::Do(Set("model".into(), "provider/name".into())),
    ] {
        assert!(!q.expects_small_reply());
    }
    let ahead = prefetch::ReadAhead::default();
    let q = Query::Do(Cancel("run".into()));
    for (wire, accepts) in [
        (b"{\"type\":\"ok\"}\n".as_slice(), true),
        (b"{\"type\":\"ok\"}".as_slice(), false),
        (b"{\"type\":\"paired\"}\n".as_slice(), false),
        (b"{\"type\":\"ok\"}\n{\"type\":\"ok\"}\n".as_slice(), false),
    ] {
        let mut rest = wire;
        let got = ahead.foreground_with("chat", &q, || read_small_rpc_bytes(|buf| {
            let n = buf.len().min(6).min(rest.len());
            buf[..n].copy_from_slice(&rest[..n]);
            rest = &rest[n..];
            Ok(n)
        }));
        assert_eq!(matches!(got, Ok(Reply::Ok)), accepts, "{wire:?}");
    }
}

#[test]
fn watch_row_checks_accept_any_order_and_reject_duplicate_or_invalid_rows() {
    let state: State = serde_json::from_value(serde_json::json!({
        "chat": "a", "title": "Example", "messages": [
            {"id":"z", "role":"assistant", "text":"latest", "streaming":false},
            {"id":"α", "role":"user", "text":"earliest", "streaming":false},
            {"id":"middle", "role":"assistant", "text":"middle", "streaming":false}
        ],
        "requests": [], "truncated": false
    })).unwrap();
    let mut rows = state.messages;
    assert!(valid_rows(&rows));
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["z", "α", "middle"]);
    rows[2].id = "z".into();
    assert!(!valid_rows(&rows));
    rows[2].id = String::new();
    assert!(!valid_rows(&rows));
    rows[2].id = "x".repeat(513);
    assert!(!valid_rows(&rows));
    rows[2].id = "again".into();
    rows[2].turn = Some(TurnInfo {
        model: "test".into(), tps: Some(-0.5), input_tokens: None,
        output_tokens: None, cached_input_tokens: None,
    });
    assert!(!valid_rows(&rows));
    rows[2].turn.as_mut().unwrap().tps = Some(0.0);
    assert!(valid_rows(&rows));
    assert!(!valid_rows(&vec![rows.remove(0); 101]));
}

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
        Query::Do(Send("界".repeat(11000).into(), None))
            .encode("a")
            .is_err()
    );
    let upload = Arc::new(Upload {
        name: "test.txt".into(),
        bytes: vec![0, 10, 5],
    });
    let query = Query::Do(Send("a\nb".into(), Some(upload)));
    let bytes = query.encode("chat").unwrap();
    assert!(bytes.header.ends_with(&[10]));
    assert_eq!(bytes.payload, &[0, 10, 5]);
    assert!(
        Query::Do(Set("permission_mode".into(), "any".into()))
            .encode("chat")
            .is_err()
    );
}
#[test]
fn max_attachment_reuses_the_upload_and_keeps_wire_framing() {
    const SIZE: usize = 5 * 1024 * 1024;
    let upload = Arc::new(Upload {
        name: "запись.bin".into(),
        bytes: vec![b'\n'; SIZE],
    });
    let query = Query::Do(Send("a\nb".into(), Some(upload.clone())));
    let request = query.encode("chat").unwrap();
    assert!(request.header.capacity() < 4096, "request copied an attachment");
    assert_eq!(request.payload.as_ptr(), upload.bytes.as_ptr());
    assert_eq!(request.payload.len(), SIZE);

    let header: serde_json::Value =
        serde_json::from_slice(request.header.strip_suffix(b"\n").unwrap()).unwrap();
    assert_eq!(header["op"], "send_files");
    assert_eq!(header["chat"], "chat");
    assert_eq!(header["text"], "a\nb");
    assert_eq!(header["files"][0]["name"], "запись.bin");
    assert_eq!(header["files"][0]["size"], SIZE);
    assert!(Uuid::parse_str(header["id"].as_str().unwrap()).is_ok());

    let list = Query::List;
    let request = list.encode("chat").unwrap();
    assert_eq!(&request.header[..], br#"{"op":"list"}"#);
    assert!(request.payload.is_empty());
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
fn medium_watch_frames_release_only_sustained_oversized_scratch() {
    fn state(text_len: usize) -> Vec<u8> {
        let mut bytes = serde_json::to_vec(&serde_json::json!({
            "type": "state", "chat": "a", "title": "Test", "requests": [], "truncated": false,
            "messages": [{"id":"row", "role":"assistant", "text":"x".repeat(text_len), "streaming":false}],
        })).unwrap();
        bytes.push(b'\n');
        bytes
    }

    fn feed(frame: &mut Frames, bytes: &[u8], text_len: usize) {
        let mut seen = 0;
        for chunk in bytes.chunks(READ_BUFFER_BYTES - 7) {
            frame.feed(chunk, "a", |s| {
                seen += 1;
                assert_eq!(s.messages[0].text.len(), text_len);
                Ok(())
            }).unwrap();
        }
        assert_eq!(seen, 1);
    }

    let large_len = 2 * 1024 * 1024;
    let medium_len = 180 * 1024;
    let mut frame = Frames::default();
    let big = state(large_len);
    let medium = state(medium_len);
    feed(&mut frame, &big, large_len);
    let before = frame.bytes.capacity();
    assert!(before >= large_len);
    for _ in 0..2 {
        feed(&mut frame, &medium, medium_len);
        assert_eq!(frame.bytes.capacity(), before);
    }
    feed(&mut frame, &big, large_len);
    let before = frame.bytes.capacity();
    for _ in 0..2 {
        feed(&mut frame, &medium, medium_len);
        assert_eq!(frame.bytes.capacity(), before);
    }
    feed(&mut frame, &medium, medium_len);
    let steady = frame.bytes.capacity();
    eprintln!("medium watch scratch capacity {before} → {steady}");
    assert!(steady >= medium.len() && steady <= 256 * 1024);
    feed(&mut frame, &medium, medium_len);
    assert_eq!(frame.bytes.capacity(), steady);
}

#[test]
fn watch_releases_outlier_frame_scratch_only_after_small_frames_return() {
    const PING: &[u8] = b"{\"type\":\"ping\"}\n";
    let mut f = Frames::default();

    // A complete small line is borrowed from the current read.
    f.feed(PING, "a", |_| panic!("ping is not a state")).unwrap();
    assert_eq!(f.bytes.capacity(), 0);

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
        assert!(f.bytes.is_empty());
        assert!(f.bytes.capacity() >= data.len() - 1);
    }

    // Interleaved heartbeats must not force the watch to regrow the
    // same reassembly buffer. Idle heartbeats still release it.
    let capacity = f.bytes.capacity();
    for _ in 0..3 {
        f.feed(PING, "a", |_| panic!("ping is not a state")).unwrap();
        eprintln!("scratch after interleaved heartbeat: {}", f.bytes.capacity());
        assert_eq!(f.bytes.capacity(), capacity);
        let mut seen = 0;
        for chunk in data.chunks(64 * 1024 - 1) {
            f.feed(chunk, "a", |s| {
                assert_eq!(s.messages.len(), 10);
                seen += 1;
                Ok(())
            }).unwrap();
        }
        assert_eq!(seen, 1);
        assert_eq!(f.bytes.capacity(), capacity);
    }
    for _ in 0..2 {
        f.feed(PING, "a", |_| panic!("ping is not a state")).unwrap();
        assert_eq!(f.bytes.capacity(), capacity);
    }
    f.feed(PING, "a", |_| panic!("ping is not a state")).unwrap();
    assert_eq!(f.bytes.capacity(), 0);
    for byte in PING {
        f.feed(&[*byte], "a", |_| panic!("ping is not a state"))
            .unwrap();
    }
    assert!(f.bytes.capacity() > 0);
    assert!(f.bytes.is_empty());
}


#[test]
fn legal_near_limit_watch_snapshot_does_not_double_its_scratch_buffer() {
    let mut state = serde_json::json!({
        "type":"state", "chat":"a", "title":"Test", "requests":[], "truncated":false,
        "messages": (0..50).map(|i| serde_json::json!({
            "id": format!("row-{i}"), "role":"assistant", "text":"x".repeat(83_700),
            "streaming":false
        })).collect::<Vec<_>>(),
    });
    let original = serde_json::to_vec(&state).unwrap().len();
    let padding = MAX_FRAME - 1 - original;
    state["messages"][49]["text"] = "x".repeat(83_700 + padding).into();
    let mut frame = serde_json::to_vec(&state).unwrap();
    frame.push(b'\n');
    assert_eq!(frame.len(), MAX_FRAME);

    let mut parser = Frames::default();
    let mut snapshots = 0;
    for chunk in frame.chunks(READ_BUFFER_BYTES - 7) {
        parser.feed(chunk, "a", |state| {
            snapshots += 1;
            assert_eq!(state.messages.len(), 50);
            assert_eq!(state.messages[49].text.len(), 83_700 + padding);
            Ok(())
        }).unwrap();
    }
    assert_eq!(snapshots, 1);
    assert!(parser.bytes.is_empty());
    eprintln!("scratch capacity after a legal near-limit snapshot: {}", parser.bytes.capacity());
    assert!(parser.bytes.capacity() <= MAX_FRAME);
}

/// From gpui-lab with Desktop's PROTEUS_TEST_PAIRING_FILE (named `ticket`):
/// `export PROTEUS_TEST_DIRECT_ADDR="$(cat "$PROTEUS_TEST_PAIRING_FILE.addr")"`
/// `../scripts/forge test --locked --lib remote::tests::desktop_interop -- --ignored --exact`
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
    let client = Arc::new(Link::connect(&ticket.identity, Some(&ticket.code), port).unwrap());
    // Pair the second PC, relaunch from the protected record, forget just
    // that PC and reconnect to the first without a new invitation.
    let client = if let Some(path) = std::env::var_os("PROTEUS_TEST_SECOND_FILE") {
        use crate::remote::peers::Store;
        let path = std::path::PathBuf::from(path);
        let second = Ticket::parse(&Zeroizing::new(std::fs::read_to_string(&path).unwrap())).unwrap();
        let other_port = std::fs::read_to_string(path.with_extension("addr")).unwrap().trim()
            .strip_prefix("127.0.0.1:").unwrap().parse::<u16>().unwrap();
        let mut store = Store::decode(&ticket.identity.encode()).unwrap();
        let a = ticket.identity.peer_id();
        let b = second.identity.peer_id();
        assert_ne!(a, b);
        assert!(matches!(client.query("", &Query::List), Ok(Reply::Chats { .. })));
        drop(client);
        let other = Link::connect(&second.identity, Some(&second.code), other_port).unwrap();
        store.add(second.identity).unwrap();
        assert!(matches!(other.query("", &Query::List), Ok(Reply::Chats { .. })));
        drop(other);
        let saved = store.encode();
        for (peer, target) in [(a, port), (b, other_port)] {
            let mut copy = Store::decode(&saved).unwrap();
            copy.select(peer).unwrap();
            let id = Store::decode(&copy.encode()).unwrap().take().unwrap();
            let client = Link::connect(&id, None, target).unwrap();
            assert!(matches!(client.query("", &Query::List), Ok(Reply::Chats { .. })));
            if peer == b { client.query("", &Query::Do(Action::Forget)).unwrap(); }
        }
        store.remove(b).unwrap();
        let remaining = Store::decode(&store.encode()).unwrap().take().unwrap();
        assert_eq!(remaining.peer_id(), a);
        Arc::new(Link::connect(&remaining, None, port).unwrap())
    } else { client };
    let Reply::Chats { chats, folders, summaries } = client.query("", &Query::List).unwrap() else {
        panic!()
    };
    assert!(folders && summaries);
    let id = &chats[0].id;
    assert!(chats[0].archived);
    let query = |q| client.query(id, &q).unwrap();
    let act = |op| query(Query::Do(op));
    let Reply::Options { settings, picker_supported: true, blocked: false, .. } = query(Query::Options) else {
        panic!()
    };
    assert_eq!(settings[0].value, "Atlas");
    let Reply::Providers { catalog, .. } = query(Query::Providers) else { panic!() };
    assert_eq!(catalog.providers[0].models[0].id, "Atlas");
    let hide = PickerEdit { revision: catalog.revision, provider: 0, model: 0,
        change: PickerChange::Visible { visible: false } };
    let Reply::Providers { catalog, blocked: true, settings, .. } = act(SetPicker(hide.clone())) else { panic!() };
    assert!(!catalog.providers[0].models[0].visible);
    assert_eq!(settings[0].options.len(), 1);
    assert_eq!(settings[0].options[0].name, "Orion");
    assert!(matches!(client.query(id, &Query::Do(SetPicker(hide))), Err(Failure::Stale)));
    assert!(matches!(query(Query::Options), Reply::Options { blocked: true, .. }));
    let stream = client.watch_stream().unwrap();
    Link::start_watch(&stream, id, summaries).unwrap();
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
    let mut thread = parity::history(&client, id, idle);
    let link = thread.rows[200].child.as_ref().unwrap();
    for before in [None, Some(1)] {
        let Reply::Child { page, .. } = query(Query::Child(link.watch, link.id, before)) else {
            panic!("expected child history")
        };
        assert_eq!(page.messages.len(), 1);
        assert_eq!(page.older, before.is_none().then_some(1));
        assert!(!page.active);
    }
    let live = thread.rows.back().unwrap();
    let watch = live.tool_layout.as_ref().unwrap().watch.unwrap();
    let Reply::ToolDetail { detail, .. } = query(Query::Detail(watch, live.id.clone())) else {
        panic!()
    };
    assert_eq!(detail.subject, "echo demo");
    let Reply::Options { settings, blocked: false, .. } = act(Set("model".into(), "Orion".into())) else {
        panic!()
    };
    assert_eq!(settings[0].value, "Orion");
    let file = Upload {
        name: "test.bin".into(),
        bytes: (0..137123).map(|i| i as u8).collect(),
    };
    let mut image = Attachment::document(Arc::new(Upload {
        name: "logo.png".into(),
        bytes: include_bytes!("../../../branding/icon.png").to_vec(),
    }));
    image.image = true;
    let mut files = Attachments::default();
    files.append(vec![image, Attachment::document(Arc::new(file))]).unwrap();
    act(Send(" Проба\n".into(), files.into_body()));
    let mut progress = crate::progress::Progress::default();
    let pending = until(|s| s.requests.len() == 2);
    assert_eq!(progress.observe(&pending).unwrap().phase, crate::progress::Phase::Approval);
    thread.replace(pending);
    act(Approve("a".into(), true));
    act(Answer(
        "q".into(),
        BTreeMap::from([("color".into(), vec!["Синий".into()])]),
    ));
    thread.replace(until(|s| s.requests.is_empty() && s.run_id.is_some()));
    act(Send("Далее".into(), None));
    let active = until(|s| !s.queue_controls.is_empty());
    let quota = active.quota.as_ref().unwrap();
    assert_eq!(crate::indicators::quota::left(quota), Some(42.));
    let context = active.context.as_ref().unwrap();
    assert_eq!(context.used, 1200);
    let parts = crate::context::parts(context).unwrap().0;
    assert_eq!(parts[0].label, "история сообщений");
    assert_eq!(parts[0].value, 1200.);
    assert_eq!(parts[1].value, 6000.);
    assert_eq!(parts[2].value, 800.);
    assert_eq!(active.live_usage.as_ref().unwrap().output_tokens, Some(80));
    assert_eq!(active.session_usage.as_ref().unwrap().input_tokens, Some(3200));
    let cache = active.cache.as_ref().unwrap();
    assert_eq!((cache.input, cache.hits, cache.unmeasured), (1200, 200, 1));
    // Exercise the same run-specific action as the background notification.
    let status = progress.observe(&active).unwrap();
    assert_eq!(status.phase, crate::progress::Phase::Writing);
    parity::queue(&mut thread, active, false);
    assert_eq!((status.output, status.queued), (Some(80), 1));
    assert!(matches!(act(progress.claim(status.ticket).unwrap()), Reply::Ok));
    assert!(progress.claim(status.ticket).is_none());
    let done = until(|s| s.run_id.is_none());
    let row = Uuid::from_u128(3);
    assert_eq!(progress.observe(&done).unwrap().phase, crate::progress::Phase::Idle);
    parity::queue(&mut thread, done, true);
    let turn = thread.last_turn().unwrap();
    assert_eq!(turn.tps, Some(24.8));
    assert_eq!(turn.cached_input_tokens, Some(189));
    let edit = crate::wire::QueueOp::Edit { bytes: "Далее".len() };
    assert_eq!(thread.queue_command(row, edit), Some("Далее"));
    act(Queue(row, edit));
    thread.replace(until(|s| s.queue_controls.is_empty()));
    assert_eq!(thread.retained_history_rows(), 300);
    assert_eq!(thread.rows.len(), 303);
    assert!(thread.queue_command(row, edit).is_none());
    stream.cancel();
    drop(stream);
    act(Forget);
}

#[test]
fn queue_actions_address_one_row_without_retransmitting_the_draft() {
    use crate::wire::QueueOp;
    let row = Uuid::from_u128(42);
    for (op, expected) in [
        (QueueOp::Edit { bytes: 9 }, json!({"edit":{"bytes":9}})),
        (QueueOp::Discard, json!("discard")),
        (QueueOp::Resend, json!("resend")),
    ] {
        let q = Query::Do(Action::Queue(row, op));
        let request = q.encode("session").unwrap();
        assert!(request.payload.is_empty());
        let mut header: serde_json::Value = serde_json::from_slice(&request.header).unwrap();
        let id = header.as_object_mut().unwrap().remove("id").unwrap();
        let id = Uuid::parse_str(id.as_str().unwrap()).unwrap();
        assert!(!id.is_nil() && id != row);
        assert_eq!(header, json!({
            "op":"queue", "chat":"session", "message_id":row, "command":expected
        }));
    }
}

#[test]
fn encodes_unicode_messages_and_answers_without_changing_wire_shape() {
    let responses = [
        ("choice".into(), vec!["альфа".into(), "🦀".into()]),
        ("空".into(), vec!["\nhello\t".into()]),
    ]
    .into_iter()
    .collect::<BTreeMap<_, _>>();
    fn check(query: Query, mut expected: serde_json::Value) {
        let encoded = query.encode("chat").unwrap();
        assert!(encoded.payload.is_empty());
        assert!(!encoded.header.ends_with(b"\n"));
        let mut actual: serde_json::Value = serde_json::from_slice(&encoded.header).unwrap();
        assert!(Uuid::parse_str(actual["id"].as_str().unwrap()).is_ok());
        actual.as_object_mut().unwrap().remove("id");
        assert_eq!(actual, expected.take());
    }
    check(
        Query::Do(Action::Send("Ё日\n\"".into(), None)),
        json!({"op":"send", "chat":"chat", "text":"Ё日\n\""}),
    );
    check(
        Query::Do(Action::Answer("prompt".into(), responses.clone())),
        json!({"op":"answer", "chat":"chat", "request_id":"prompt", "answers":responses}),
    );
}

#[test]
fn rejects_json_escape_expansion_and_preserves_the_exact_header_limit() {
    let answers = |len| {
        Query::Do(Action::Answer(
            "prompt".into(),
            [("choice".into(), vec!["x".repeat(len)])]
                .into_iter()
                .collect(),
        ))
    };
    let overhead = answers(0).encode("chat").unwrap().header.len();
    let exact = answers(65536 - overhead);
    assert_eq!(exact.encode("chat").unwrap().header.len(), 65536);
    assert!(matches!(
        answers(65537 - overhead).encode("chat"),
        Err(Failure::TooLarge)
    ));
    assert!(matches!(
        Query::Do(Action::Send("\u{0}".repeat(11_000).into(), None)).encode("chat"),
        Err(Failure::TooLarge)
    ));
}

#[test]
fn child_reads_are_scoped_to_a_document_watch_and_strictly_older_page() {
    let w = Uuid::from_u128(4);
    let id = Uuid::from_u128(5);
    let mut data = json!({"type":"child","chat":"root","watch":w,"id":id,"before":4,
        "page":{"messages":[],"active":true,"older":3,"clipped":false}});
    let frame = parse(&serde_json::to_vec(&data).unwrap()).unwrap();
    let read = Query::Child(w, id, Some(4));
    assert!(read.accepts("root", &frame));
    assert!(!read.accepts("other", &frame));
    assert!(!Query::Child(id, w, Some(4)).accepts("root", &frame));
    assert!(!Query::Child(w, id, None).accepts("root", &frame));
    for invalid in [0, 4, 5] {
        data["page"]["older"] = json!(invalid);
        assert!(matches!(parse(&serde_json::to_vec(&data).unwrap()), Err(Failure::Protocol)));
    }
    let sample: ChildPage = serde_json::from_str(include_str!("../preview-child.json")).unwrap();
    assert!(valid_rows(&sample.messages));
}

#[test]
fn control_headers_keep_addressing_nulls_and_generated_ids() {
    const CHAT: &str = "чат/日\n\"";
    const ROW: &str = "rows/день\0";
    let watch = Uuid::from_u128(1);
    let epoch = Uuid::from_u128(2);
    let cursor = HistoryCursor {
        watch,
        epoch,
        before: 17,
        text_end: None,
    };
    let cases = [
        (Query::List, json!({"op":"list"}), false),
        (
            Query::Folders(None),
            json!({"op":"folders","parent":null}),
            false,
        ),
        (
            Query::Folders(Some(epoch)),
            json!({"op":"folders","parent":epoch}),
            false,
        ),
        (Query::Options, json!({"op":"options","chat":CHAT}), false),
        (
            Query::History(cursor),
            json!({"op":"history","chat":CHAT,"cursor":{
                "watch":watch,"epoch":epoch,"before":17
            }}),
            false,
        ),
        (
            Query::History(HistoryCursor {
                text_end: Some(3),
                ..cursor
            }),
            json!({"op":"history","chat":CHAT,"cursor":{
                "watch":watch,"epoch":epoch,"before":17,"text_end":3
            }}),
            false,
        ),
        (
            Query::Child(watch, epoch, None),
            json!({"op":"child","chat":CHAT,"watch":watch,"id":epoch,"before":null}),
            false,
        ),
        (
            Query::Child(watch, epoch, Some(5)),
            json!({"op":"child","chat":CHAT,"watch":watch,"id":epoch,"before":5}),
            false,
        ),
        (
            Query::Detail(watch, ROW.into()),
            json!({"op":"tool_detail","chat":CHAT,"watch":watch,"row":ROW}),
            false,
        ),
        (Query::Do(Forget), json!({"op":"forget"}), false),
        (
            Query::Do(Cancel(ROW.into())),
            json!({"op":"cancel","chat":CHAT,"run_id":ROW}),
            true,
        ),
        (
            Query::Do(Approve(ROW.into(), false)),
            json!({"op":"approve","chat":CHAT,"request_id":ROW,"approved":false}),
            true,
        ),
        (
            Query::Do(Approve(ROW.into(), true)),
            json!({"op":"approve","chat":CHAT,"request_id":ROW,"approved":true}),
            true,
        ),
        (
            Query::Do(Set("model".into(), "go/模型".into())),
            json!({"op":"set_option","chat":CHAT,"setting":"model","value":"go/模型"}),
            true,
        ),
        (
            Query::Do(Set("reasoning_effort".into(), "high".into())),
            json!({"op":"set_option","chat":CHAT,"setting":"reasoning_effort","value":"high"}),
            true,
        ),
        (
            Query::Do(New(None)),
            json!({"op":"new","project":null}),
            true,
        ),
        (
            Query::Do(New(Some(epoch))),
            json!({"op":"new","project":epoch}),
            true,
        ),
    ];
    for (query, expected, generated_id) in cases {
        let request = query.encode(CHAT).unwrap();
        assert!(request.payload.is_empty());
        assert_eq!(request.header.last(), Some(&b'}'));
        let mut actual: serde_json::Value = serde_json::from_slice(&request.header).unwrap();
        if generated_id {
            let actual_id = Uuid::parse_str(actual["id"].as_str().unwrap()).unwrap();
            assert_eq!(actual_id.get_version_num(), 4);
            actual.as_object_mut().unwrap().remove("id");
        }
        assert_eq!(actual, expected);
    }
}

#[test]
fn control_headers_keep_the_setting_allowlist_and_expanded_byte_limit() {
    let setting = |value| Query::Do(Set("model".into(), value));
    let overhead = setting(String::new()).encode("a").unwrap().header.len();
    assert_eq!(
        setting("x".repeat(65536 - overhead))
            .encode("a")
            .unwrap()
            .header
            .len(),
        65536
    );
    assert!(matches!(
        setting("x".repeat(65537 - overhead)).encode("a"),
        Err(Failure::TooLarge)
    ));
    assert!(matches!(
        setting("\0".repeat(11_000)).encode("a"),
        Err(Failure::TooLarge)
    ));
    for key in ["Model", "permission_mode", "sandbox_mode", ""] {
        assert!(matches!(
            Query::Do(Set(key.into(), "x".into())).encode("a"),
            Err(Failure::Rejected)
        ));
    }
}

#[test]
fn summary_roles_are_negotiated_for_both_catalog_decoders() {
    for enabled in [false, true] {
        let mut body = json!({"type":"chats", "chats":[]});
        if enabled { body["summaries"] = true.into(); }
        let bytes = format!("{body}\n");
        for reply in [parse_rpc(bytes.as_bytes()), parse_catalog_rpc(bytes.as_bytes())] {
            let Reply::Chats { summaries, .. } = reply.unwrap() else { panic!("not a catalog") };
            assert_eq!(summaries, enabled);
            let watch: serde_json::Value = serde_json::from_str(&Link::watch_header("chat", summaries)).unwrap();
            if enabled {
                assert_eq!(watch["summaries"], true);
            } else {
                assert_eq!(watch, json!({"op":"watch","chat":"chat"}));
            }
        }
    }
}

#[test]
fn picker_is_scoped_to_this_chat_and_old_hosts_remain_readable() {
    let old = b"{\"type\":\"options\",\"chat\":\"c\",\"settings\":[]}\n";
    assert!(matches!(Query::Options.decode("c",old), Ok(Reply::Options { picker_supported: false, blocked: false, .. })));
    let revision = "a".repeat(64);
    let edit = Query::Do(Action::SetPicker(PickerEdit { revision: revision.clone(), provider: 0,
        model: 1, change: PickerChange::Move { to: 0 } }));
    let mut body = serde_json::to_vec(&json!({"type":"providers","chat":"c","blocked":false,"settings":[],
        "catalog":{"revision":revision,"providers":[]}})).unwrap();
    body.push(b'\n');
    assert!(Query::Providers.decode("c",&body).is_ok());
    assert!(edit.decode("c",&body).is_ok());
    assert!(edit.decode("b",&body).is_err());
    assert!(edit.decode("c",b"{\"type\":\"ok\"}\n").is_err());
    assert!(Query::Options.decode("c",&body).is_err());
    let bad = Query::Do(Action::SetPicker(PickerEdit { revision: "demo".into(), provider: 0,
        model: 1, change: PickerChange::Move { to: 0 } }));
    assert!(bad.encode("c").is_err());
}
