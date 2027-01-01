//! Decode ordinary watch snapshots directly into the shared wire State.
//!
//! The general internally tagged Reply decoder buffers an intermediate Serde
//! content tree before decoding State. Watches already expect State or Ping.
//! Consume the one envelope field here; let the actual State derive decode
//! every value. Unfamiliar envelopes keep using the complete Reply decoder.
use crate::wire::{Quota, State};
use serde::{
    Deserialize, Deserializer,
    de::{
        self, DeserializeSeed, IntoDeserializer, MapAccess, Visitor, value::MapAccessDeserializer,
    },
};
use std::fmt;

pub(super) struct WatchState(pub State);

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Field {
    Type,
    Chat,
    Title,
    RunId,
    ModelWaitMs,
    Context,
    LiveUsage,
    SessionUsage,
    Cache,
    Quota,
    Messages,
    Requests,
    QueueControls,
    Older,
    Truncated,
}

// Keep the original Serde content checks for provider metadata, including
// unknown nested values. Buffer only this small subtree, not the transcript.
#[derive(Deserialize)]
#[serde(untagged)]
enum QuotaField {
    Value(Option<Quota>),
}

struct Body<'a, M> {
    map: M,
    tagged: bool,
    // Outer None means the field was absent, not explicitly null.
    quota: &'a mut Option<Option<Quota>>,
}

impl<'de, M: MapAccess<'de>> MapAccess<'de> for Body<'_, M> {
    type Error = M::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        loop {
            let field = match self.map.next_key::<Field>()? {
                Some(Field::Type) => {
                    if self.tagged {
                        return Err(de::Error::duplicate_field("type"));
                    }
                    if self.map.next_value::<&str>()? != "state" {
                        return Err(de::Error::custom("not a watch state"));
                    }
                    self.tagged = true;
                    continue;
                }
                Some(Field::Chat) => "chat",
                Some(Field::Title) => "title",
                Some(Field::RunId) => "run_id",
                Some(Field::ModelWaitMs) => "model_wait_ms",
                Some(Field::Context) => "context",
                Some(Field::LiveUsage) => "live_usage",
                Some(Field::SessionUsage) => "session_usage",
                Some(Field::Cache) => "cache",
                Some(Field::Quota) => {
                    if self.quota.is_some() {
                        return Err(de::Error::duplicate_field("quota"));
                    }
                    let QuotaField::Value(quota) = self.map.next_value()?;
                    *self.quota = Some(quota);
                    continue;
                }
                Some(Field::Messages) => "messages",
                Some(Field::Requests) => "requests",
                Some(Field::QueueControls) => "queue_controls",
                Some(Field::Older) => "older",
                Some(Field::Truncated) => "truncated",
                None if self.tagged => return Ok(None),
                None => return Err(de::Error::missing_field("type")),
            };
            return seed.deserialize(field.into_deserializer()).map(Some);
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        self.map.next_value_seed(seed)
    }
}

impl<'de> Deserialize<'de> for WatchState {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Snapshot;
        impl<'de> Visitor<'de> for Snapshot {
            type Value = WatchState;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a watch state object")
            }
            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<WatchState, M::Error> {
                let mut quota = None;
                let mut state = State::deserialize(MapAccessDeserializer::new(Body {
                    map,
                    tagged: false,
                    quota: &mut quota,
                }))?;
                state.quota = quota.flatten();
                Ok(WatchState(state))
            }
        }
        de.deserialize_map(Snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{Failure, Frames, MAX_DIRECT_WATCH_FRAME, Reply, parse, parse_watch};
    use serde_json::json;

    fn direct_and_previous(input: &[u8]) {
        let Reply::State(a) = parse(input).unwrap() else {
            panic!("expected state")
        };
        let Reply::State(b) = parse_watch(input, &mut false).unwrap() else {
            panic!("expected state")
        };
        assert_eq!(
            serde_json::to_vec(&a).unwrap(),
            serde_json::to_vec(&b).unwrap()
        );
    }

    #[test]
    fn volume_keeps_the_watch_fast_path_and_rejects_impossible_ratios() {
        let mut frame = json!({"type":"state", "chat":"a", "title":"", "requests":[],
            "run_id":"r", "truncated":false, "messages":[],
            "session_usage":{"input_tokens":1200,"model":""},
            "cache":{"requests":1,"input":900,"hits":200,"unmeasured":0,"last":0.25}});
        let bytes = serde_json::to_vec(&frame).unwrap();
        let state = serde_json::from_slice::<WatchState>(&bytes).unwrap().0;
        assert_eq!(state.session_usage.unwrap().input_tokens, Some(1200));
        assert_eq!(state.cache.unwrap().hits, 200);
        direct_and_previous(&bytes);
        frame["cache"]["last"] = json!(2.0);
        assert!(parse_watch(&serde_json::to_vec(&frame).unwrap(), &mut false).is_err());
    }

    #[test]
    fn model_wait_does_not_disable_direct_watch_or_require_an_updated_host() {
        let mut frame = json!({"type":"state", "chat":"a", "title":"", "requests":[],
            "run_id":"r", "truncated":false, "messages":[]});
        for age in [None, Some(0), Some(9400)] {
            if let Some(ms) = age {
                frame["model_wait_ms"] = json!(ms);
            }
            let bytes = serde_json::to_vec(&frame).unwrap();
            let state = serde_json::from_slice::<WatchState>(&bytes).unwrap().0;
            assert_eq!(state.model_wait_ms, age);
            direct_and_previous(&bytes);
        }
    }

    #[test]
    fn direct_state_matches_the_legacy_decoder_independent_of_tag_order() {
        let base = json!({"chat":"a","title":"Запись 🦀","requests":[],"truncated":false,
            "messages":[{"id":"α","role":"assistant","text":"one\n二","streaming":true}]});
        let fields = base.to_string();
        let fields = &fields[1..fields.len() - 1];
        for input in [
            format!(r#"{{"type":"state",{fields}}}"#),
            format!(r#"{{{fields},"type":"state"}}"#),
        ] {
            assert!(serde_json::from_str::<WatchState>(&input).is_ok());
            direct_and_previous(input.as_bytes());
            let bytes = format!("{input}\n").into_bytes();
            let mut parsed = 0;
            let mut frames = Frames::default();
            for chunk in bytes.chunks(19) {
                frames
                    .feed(chunk, "a", |state| {
                        assert_eq!(state.messages[0].text, "one\n二");
                        parsed += 1;
                        Ok(())
                    })
                    .unwrap();
            }
            assert_eq!(parsed, 1);
        }
        // A future field falls back to the common decoder, with no loss
        // of compatibility or change to the State representation.
        let extension = format!(r#"{{"future":{{"extra":42}},{fields},"type":"state"}}"#);
        assert!(serde_json::from_str::<WatchState>(&extension).is_err());
        direct_and_previous(extension.as_bytes());
    }

    // The phone's bundled preview uses the same quota types as Desktop.
    // Construct a valid watched tail around that sample rather than send
    // the preview's local-only example child handle over the wire.
    fn quota_frame() -> serde_json::Value {
        let sample: serde_json::Value =
            serde_json::from_str(include_str!("../preview.json")).unwrap();
        let mut quota = sample["quota"].clone();
        quota["buckets"][0]["windows"][0]["amount"] =
            json!({"used":0.0049,"limit":5.25,"unit":"USD"});
        quota["buckets"][0]["windows"][0]["used_percent"] = json!(100.025);
        quota["buckets"][0]["windows"][0]["extra"] = json!({"future":true});
        quota["buckets"][0]["windows"][1]["resets_at"] = serde_json::Value::Null;
        let mut info = quota["buckets"][0].clone();
        info["informational"] = json!(true);
        info["allowed"] = json!(false);
        info["limit_reached"] = json!(true);
        quota["buckets"].as_array_mut().unwrap().push(info);
        json!({
            "type":"state","chat":"a","title": sample["title"], "requests":[],
            "run_id":"root","messages":[{"id":"row","role":"assistant","text":"hello","streaming":true}],
            "truncated":false,"context":sample["context"],"quota":quota,
        })
    }

    #[test]
    fn current_quota_envelopes_do_not_park_the_fast_watch_decoder() {
        let mut state = quota_frame();
        for next in [
            Some(state["quota"].clone()),
            Some(serde_json::Value::Null),
            None,
        ] {
            state.as_object_mut().unwrap().remove("quota");
            if let Some(q) = next {
                state["quota"] = q;
            }
            for early in [true, false] {
                let mut body = state.clone();
                body.as_object_mut().unwrap().remove("type");
                let body = body.to_string();
                let body = &body[1..body.len() - 1];
                let input = if early {
                    format!(r#"{{"type":"state",{body}}}"#)
                } else {
                    format!(r#"{{{body},"type":"state"}}"#)
                };
                direct_and_previous(input.as_bytes());
                assert!(serde_json::from_str::<WatchState>(&input).is_ok());
                let mut frames = Frames::default();
                let framed = format!("{input}\n");
                let mut received = 0;
                for part in framed.as_bytes().chunks(19) {
                    frames
                        .feed(part, "a", |decoded| {
                            if let Some(q) = &decoded.quota {
                                assert_eq!(
                                    q.buckets[0].windows[0].amount.as_ref().unwrap().used,
                                    0.0049
                                );
                                assert!(q.buckets[1].informational);
                            }
                            received += 1;
                            Ok(())
                        })
                        .unwrap();
                }
                assert_eq!(received, 1);
                assert!(
                    !frames.legacy_state,
                    "current schema must not park direct decoding"
                );
            }
        }
    }

    #[test]
    fn quota_keeps_existing_fallback_and_envelope_validation() {
        let input = quota_frame().to_string();
        let mut frames = Frames::default();
        let late = format!(
            r#"{{{},"zz_future":[{{"enabled":true}}]}}"#,
            &input[1..input.len() - 1]
        );
        assert!(serde_json::from_str::<WatchState>(&late).is_err());
        let wire = format!("{late}\n");
        frames
            .feed(wire.as_bytes(), "a", |s| {
                assert!(s.quota.is_some());
                Ok(())
            })
            .unwrap();
        assert!(
            frames.legacy_state,
            "unfamiliar top-level field still falls back"
        );

        // An ignored field must not make the new path accept a provider
        // frame that the original buffered quota decoder would reject.
        for ignored in [r#"{"value":1e309}"#, r#"{"value":["\ud800"]}"#] {
            let invalid_nested = format!(
                r#"{{"type":"state","chat":"a","title":"t","truncated":false,"quota":{{"observed_at":123,"buckets":[],"unknown":{ignored}}},"requests":[],"messages":[]}}"#,
            );
            assert!(matches!(
                parse(invalid_nested.as_bytes()),
                Err(Failure::Protocol)
            ));
            assert!(matches!(
                parse_watch(invalid_nested.as_bytes(), &mut false),
                Err(Failure::Protocol)
            ));
        }

        let duplicate = format!(r#"{{{},"quota":null}}"#, &input[1..input.len() - 1]);
        let mut invalid = quota_frame();
        invalid["quota"]["buckets"][0]["windows"][0]["used_percent"] = json!("bad");
        for bad in [duplicate, invalid.to_string()] {
            assert!(matches!(parse(bad.as_bytes()), Err(Failure::Protocol)));
            assert!(matches!(
                parse_watch(bad.as_bytes(), &mut false),
                Err(Failure::Protocol)
            ));
        }
        // A quota does not admit a response for another chat.
        assert!(matches!(
            Frames::default().feed(format!("{input}\n").as_bytes(), "other", |_| panic!()),
            Err(Failure::Protocol)
        ));
    }

    #[test]
    fn watch_state_retains_envelope_and_existing_frame_checks() {
        let fields = r#""chat":"a","title":"Test","requests":[],"messages":[],"truncated":false"#;
        for tail in [
            "",
            r#", "type":"state", "type":"state""#,
            r#", "type":"state", "messages":[]"#,
        ] {
            let input = format!("{{{fields}{tail}}}");
            assert!(matches!(
                parse_watch(input.as_bytes(), &mut false),
                Err(Failure::Protocol)
            ));
        }
        let wrong = format!(r#"{{"type":"state",{fields}}}"#);
        let wire = format!("{wrong}\n");
        assert!(matches!(
            Frames::default().feed(wire.as_bytes(), "different", |_| panic!()),
            Err(Failure::Protocol)
        ));
        assert!(matches!(
            parse_watch(
                br#"{"type":"error","code":"busy","message":"try later"}"#,
                &mut false
            ),
            Err(Failure::Busy)
        ));
        assert!(matches!(
            parse_watch(br#"{"type":"ping"}"#, &mut false),
            Ok(Reply::Ping)
        ));
        let invalid = json!({"type":"state","chat":"a","title":"Test","requests":[],"truncated":false,
            "messages":[{"id":"","role":"assistant","text":"one","streaming":false}]});
        let invalid = invalid.to_string();
        assert!(serde_json::from_str::<WatchState>(&invalid).is_ok());
        assert!(matches!(
            parse_watch(invalid.as_bytes(), &mut false),
            Err(Failure::Protocol)
        ));
    }

    #[test]
    fn future_metadata_falls_back_once_and_only_within_the_direct_size_budget() {
        fn frame(text: &str) -> String {
            // The novel property is last so the direct reader must reach
            // the end before discovering a future envelope.
            format!(
                r#"{{"type":"state","chat":"a","title":"Title","requests":[],"messages":[{{"id":"row","role":"assistant","text":"{text}","streaming":false}}],"truncated":false,"future":true}}"#
            )
        }
        let empty = frame("").len();
        for target in [
            MAX_DIRECT_WATCH_FRAME - 1,
            MAX_DIRECT_WATCH_FRAME,
            MAX_DIRECT_WATCH_FRAME + 1,
        ] {
            let mut frames = Frames::default();
            let input = frame(&"x".repeat(target - empty));
            assert_eq!(input.len(), target);
            let wire = format!("{input}\n");
            frames
                .feed(wire.as_bytes(), "a", |state| {
                    assert_eq!(state.messages[0].text.len(), target - empty);
                    Ok(())
                })
                .unwrap();
            let uses_legacy_only = target <= MAX_DIRECT_WATCH_FRAME;
            assert_eq!(frames.legacy_state, uses_legacy_only);
            // Ping and subsequent normal frames never re-enable the
            // speculative decode after a successful compatibility fallback.
            frames
                .feed(b"{\"type\":\"ping\"}\n", "a", |_| panic!())
                .unwrap();
            frames.feed(wire.as_bytes(), "a", |_| Ok(())).unwrap();
            assert_eq!(frames.legacy_state, uses_legacy_only);
        }
    }
}
