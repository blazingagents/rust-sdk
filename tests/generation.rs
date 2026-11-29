mod support;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::time::Duration;

use blazing_agents::Error;
use blazing_agents::error::{ErrorCode, ObjectErrorKind, StreamErrorKind};
use blazing_agents::generation::{ObjectSchema, SavedPrompt};
use blazing_agents::types::Metadata;
use futures_util::TryStreamExt;
use serde_json::json;
use support::{api_error, json_body, mock, requests};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

#[derive(Debug, serde::Deserialize, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
struct Triage {
    priority: u8,
    summary: String,
}

fn text(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.as_bytes().to_vec(), "text/plain; charset=utf-8")
}

#[tokio::test]
async fn completion_sends_the_prompt_and_returns_the_text() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .and(path("/v1/turns/agents/ag_1/generation"))
        .respond_with(text("Hello there"))
        .mount(&server)
        .await;

    let answer = client.completion("ag_1", "Say hi").await.unwrap();

    assert_eq!(answer, "Hello there");
    let sent = requests(&server).await;
    assert_eq!(
        json_body(&sent[0]),
        json!({ "prompt": "Say hi", "output": { "type": "text" } })
    );
}

#[tokio::test]
async fn saved_prompts_send_their_id_and_variables() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .respond_with(text("ok"))
        .mount(&server)
        .await;

    client
        .completion("ag_1", SavedPrompt::new("prompt_1").var("audience", "devs"))
        .user_id("customer_123")
        .await
        .unwrap();

    let sent = requests(&server).await;
    assert_eq!(
        json_body(&sent[0]),
        json!({
            "promptId": "prompt_1",
            "variables": { "audience": "devs" },
            "output": { "type": "text" },
            "userId": "customer_123"
        })
    );
}

#[tokio::test]
async fn object_sends_the_schema_and_decodes_the_result() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .respond_with(text(r#"{"priority": 2, "summary": "double charge"}"#))
        .mount(&server)
        .await;
    let schema = json!({ "type": "object", "properties": { "priority": { "type": "integer" } } });

    let triage: Triage = client
        .object(
            "ag_1",
            "Triage it",
            ObjectSchema::from_json_schema(schema.clone()),
        )
        .await
        .unwrap();

    assert_eq!(
        triage,
        Triage {
            priority: 2,
            summary: "double charge".to_owned()
        }
    );
    let sent = requests(&server).await;
    assert_eq!(
        json_body(&sent[0]),
        json!({ "prompt": "Triage it", "output": { "type": "object", "schema": schema } })
    );
}

#[tokio::test]
async fn object_failures_are_told_apart() {
    let (server, client) = mock().await;
    for (body, kind, message) in [
        (
            r#"{"priority": 2,"#,
            ObjectErrorKind::Truncated,
            "the agent produced truncated JSON",
        ),
        (
            "not json at all",
            ObjectErrorKind::InvalidJson,
            "the agent produced invalid JSON",
        ),
        (
            r#"{"priority": "high", "summary": "x"}"#,
            ObjectErrorKind::Mismatch,
            "the generated object did not match the requested output type",
        ),
    ] {
        server.reset().await;
        Mock::given(method("POST"))
            .respond_with(text(body).insert_header("x-request-id", "req_object"))
            .mount(&server)
            .await;

        let error = client
            .object::<Triage>(
                "ag_1",
                "Triage it",
                ObjectSchema::from_json_schema(json!({})),
            )
            .await
            .unwrap_err();

        assert_eq!(error.to_string(), message);
        assert_eq!(error.status(), Some(200));
        assert_eq!(error.request_id(), Some("req_object"));
        assert_eq!(error.code(), None);
        let Error::Object(object) = &error else {
            panic!("expected an object error for {body:?}, got {error:?}");
        };
        assert_eq!(object.kind(), kind, "{body:?}");
        assert_eq!(object.text(), body);
        assert_eq!(object.meta().status(), 200);
        assert_eq!(object.meta().request_id(), Some("req_object"));
        let source = std::error::Error::source(object.as_ref()).expect("the serde error");
        assert!(source.is::<serde_json::Error>(), "{source:?}");
    }
}

#[cfg(feature = "schemars")]
#[test]
fn object_schemas_derive_from_the_type() {
    let schema = ObjectSchema::<Triage>::derive();
    assert_eq!(schema.schema()["type"], "object");
    assert!(schema.schema()["properties"]["summary"].is_object());
}

#[tokio::test]
async fn completion_stream_yields_deltas_and_the_final_text() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .and(path("/v1/turns/agents/ag_1/generation"))
        .respond_with(text("Hello, wörld"))
        .mount(&server)
        .await;

    let mut stream = client.completion_stream("ag_1", "Say hi").await.unwrap();

    assert_eq!(stream.meta().status(), 200);
    let first = stream.try_next().await.unwrap().unwrap();
    assert!(!first.is_empty());
    assert!("Hello, wörld".starts_with(&first));
    let full = stream.final_text().await.unwrap();
    assert_eq!(full, "Hello, wörld");
    let sent = requests(&server).await;
    assert_eq!(
        json_body(&sent[0]),
        json!({ "prompt": "Say hi", "output": { "type": "text" } })
    );
}

#[tokio::test]
async fn object_stream_yields_json_text_and_decodes_at_the_end() {
    let (server, client) = mock().await;
    let body = r#"{"priority": 1, "summary": "late delivery"}"#;
    Mock::given(method("POST"))
        .respond_with(text(body))
        .mount(&server)
        .await;

    let stream = client
        .object_stream::<Triage>(
            "ag_1",
            "Triage it",
            ObjectSchema::from_json_schema(json!({})),
        )
        .await
        .unwrap();
    let deltas: Vec<String> = stream.try_collect().await.unwrap();
    assert_eq!(deltas.concat(), body);

    let stream = client
        .object_stream::<Triage>(
            "ag_1",
            "Triage it",
            ObjectSchema::from_json_schema(json!({})),
        )
        .await
        .unwrap();
    let triage = stream.final_object().await.unwrap();
    assert_eq!(
        triage,
        Triage {
            priority: 1,
            summary: "late delivery".to_owned()
        }
    );
}

#[tokio::test]
async fn object_stream_failures_are_told_apart() {
    let (server, client) = mock().await;
    for (body, kind) in [
        (r#"{"priority": 2,"#, ObjectErrorKind::Truncated),
        ("not json at all", ObjectErrorKind::InvalidJson),
        (
            r#"{"priority": "high", "summary": "x"}"#,
            ObjectErrorKind::Mismatch,
        ),
    ] {
        server.reset().await;
        Mock::given(method("POST"))
            .respond_with(text(body))
            .mount(&server)
            .await;

        let stream = client
            .object_stream::<Triage>(
                "ag_1",
                "Triage it",
                ObjectSchema::from_json_schema(json!({})),
            )
            .await
            .unwrap();
        let error = stream.final_object().await.unwrap_err();

        let Error::Object(object) = error else {
            panic!("expected an object error for {body:?}, got {error:?}");
        };
        assert_eq!(object.kind(), kind, "{body:?}");
        assert_eq!(object.text(), body);
    }
}

/// Answers one request with a chunked body, one chunk per `pause`, so the
/// client reads each chunk separately. Without `complete`, the connection
/// drops before the terminating chunk.
fn chunked_body_server(pause: Duration, chunks: &[&[u8]], complete: bool) -> String {
    let chunks: Vec<Vec<u8>> = chunks.iter().map(|chunk| chunk.to_vec()).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let read = socket.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&request);
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let length = head
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|value| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if body.len() >= length {
                break;
            }
        }
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        for chunk in chunks {
            socket
                .write_all(format!("{:x}\r\n", chunk.len()).as_bytes())
                .unwrap();
            socket.write_all(&chunk).unwrap();
            socket.write_all(b"\r\n").unwrap();
            socket.flush().unwrap();
            std::thread::sleep(pause);
        }
        if complete {
            socket.write_all(b"0\r\n\r\n").unwrap();
            socket.flush().unwrap();
        }
    });
    format!("http://{address}")
}

fn client_for(base_url: String) -> blazing_agents::Client {
    blazing_agents::Client::builder()
        .api_key("test-key")
        .base_url(base_url)
        .build()
        .unwrap()
}

const CHUNK_PAUSE: Duration = Duration::from_millis(50);

#[tokio::test]
async fn a_character_split_across_chunks_is_yielded_once_complete() {
    let euro = "€".as_bytes();
    let first = [b"price: ".as_slice(), &euro[..1]].concat();
    let second = [&euro[1..], b"5".as_slice()].concat();
    let client = client_for(chunked_body_server(CHUNK_PAUSE, &[&first, &second], true));

    let mut stream = client.completion_stream("ag_1", "Price?").await.unwrap();

    assert_eq!(stream.try_next().await.unwrap().unwrap(), "price: ");
    assert_eq!(stream.try_next().await.unwrap().unwrap(), "€5");
    assert_eq!(stream.try_next().await.unwrap(), None);
    assert_eq!(stream.final_text().await.unwrap(), "price: €5");
}

#[tokio::test]
async fn chunks_inside_a_character_yield_nothing_until_it_is_whole() {
    let euro = "€".as_bytes();
    let client = client_for(chunked_body_server(
        CHUNK_PAUSE,
        &[&euro[..1], &euro[1..2], &euro[2..]],
        true,
    ));

    let mut stream = client.completion_stream("ag_1", "Currency?").await.unwrap();

    assert_eq!(stream.try_next().await.unwrap().unwrap(), "€");
    assert_eq!(stream.try_next().await.unwrap(), None);
    assert_eq!(stream.final_text().await.unwrap(), "€");
}

#[tokio::test]
async fn an_invalid_utf8_sequence_becomes_the_replacement_character() {
    let client = client_for(chunked_body_server(CHUNK_PAUSE, &[b"a\xffb"], true));

    let stream = client.completion_stream("ag_1", "Say hi").await.unwrap();

    assert_eq!(stream.final_text().await.unwrap(), "a\u{FFFD}b");
}

#[tokio::test]
async fn a_body_ending_mid_character_is_incomplete() {
    let client = client_for(chunked_body_server(CHUNK_PAUSE, &[b"ok \xe2\x82"], true));

    let mut stream = client.completion_stream("ag_1", "Say hi").await.unwrap();

    assert_eq!(stream.try_next().await.unwrap().unwrap(), "ok ");
    let error = stream.try_next().await.unwrap_err();
    let Error::Stream(stream_error) = &error else {
        panic!("expected a stream error, got {error:?}");
    };
    assert_eq!(stream_error.kind(), StreamErrorKind::Incomplete);
    assert_eq!(error.to_string(), "the stream ended before it finished");
    assert_eq!(error.status(), Some(200));
    assert!(std::error::Error::source(&error).is_none());
    let error = stream.final_text().await.unwrap_err();
    assert!(
        matches!(&error, Error::Stream(e) if e.kind() == StreamErrorKind::Incomplete),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_dropped_body_is_a_read_error_that_final_text_reports_again() {
    let client = client_for(chunked_body_server(CHUNK_PAUSE, &[b"partial"], false));

    let mut stream = client.completion_stream("ag_1", "Say hi").await.unwrap();

    assert_eq!(stream.try_next().await.unwrap().unwrap(), "partial");
    let error = stream.try_next().await.unwrap_err();
    let Error::Stream(stream_error) = &error else {
        panic!("expected a stream error, got {error:?}");
    };
    assert_eq!(stream_error.kind(), StreamErrorKind::Read);
    assert_eq!(error.to_string(), "response body read failed");
    assert!(std::error::Error::source(stream_error.as_ref()).is_some());
    let error = stream.final_text().await.unwrap_err();
    assert!(
        matches!(&error, Error::Stream(e) if e.kind() == StreamErrorKind::Read),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_buffered_completion_is_not_cut_off_by_the_timeout_once_headers_arrived() {
    let base_url = chunked_body_server(Duration::from_millis(300), &[b"Hello", b" world"], true);
    let client = blazing_agents::Client::builder()
        .api_key("test-key")
        .base_url(base_url)
        .timeout(Some(Duration::from_millis(100)))
        .build()
        .unwrap();

    let answer = client.completion("ag_1", "Say hi").await.unwrap();

    assert_eq!(answer, "Hello world");
}

#[tokio::test]
async fn every_generation_call_sends_user_id_and_metadata() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .and(path("/v1/turns/agents/ag_1/generation"))
        .respond_with(text(r#"{"priority": 2, "summary": "late"}"#))
        .mount(&server)
        .await;

    let answer = client
        .completion("ag_1", String::from("Say hi"))
        .user_id("customer_123")
        .metadata(Metadata::new().insert("team", "support"))
        .await
        .unwrap();
    assert_eq!(answer, r#"{"priority": 2, "summary": "late"}"#);
    let text = client
        .completion_stream("ag_1", "Say hi")
        .user_id("customer_123")
        .metadata(Metadata::new().insert("team", "support"))
        .await
        .unwrap()
        .final_text()
        .await
        .unwrap();
    assert_eq!(text, r#"{"priority": 2, "summary": "late"}"#);
    let triage: Triage = client
        .object(
            "ag_1",
            "Triage it",
            ObjectSchema::from_json_schema(json!({})),
        )
        .user_id("customer_123")
        .metadata(Metadata::new().insert("team", "support"))
        .await
        .unwrap();
    assert_eq!(triage.priority, 2);
    let triage = client
        .object_stream::<Triage>(
            "ag_1",
            "Triage it",
            ObjectSchema::from_json_schema(json!({})),
        )
        .user_id("customer_123")
        .metadata(Metadata::new().insert("team", "support"))
        .await
        .unwrap()
        .final_object()
        .await
        .unwrap();
    assert_eq!(triage.priority, 2);

    let sent = requests(&server).await;
    assert_eq!(sent.len(), 4);
    for request in &sent[..2] {
        assert_eq!(
            json_body(request),
            json!({
                "prompt": "Say hi",
                "output": { "type": "text" },
                "userId": "customer_123",
                "metadata": { "team": "support" }
            })
        );
    }
    for request in &sent[2..] {
        assert_eq!(
            json_body(request),
            json!({
                "prompt": "Triage it",
                "output": { "type": "object", "schema": {} },
                "userId": "customer_123",
                "metadata": { "team": "support" }
            })
        );
    }
}

#[tokio::test]
async fn a_saved_prompt_without_variables_sends_no_variables_key() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .respond_with(text("ok"))
        .mount(&server)
        .await;

    client
        .completion("ag_1", SavedPrompt::new("prompt_1"))
        .await
        .unwrap();

    let sent = requests(&server).await;
    assert_eq!(
        json_body(&sent[0]),
        json!({ "promptId": "prompt_1", "output": { "type": "text" } })
    );
}

#[test]
fn a_saved_prompt_exposes_its_id_and_variables() {
    let prompt = SavedPrompt::new("prompt_1").var("audience", "devs");

    assert_eq!(prompt.id().as_str(), "prompt_1");
    assert_eq!(
        prompt.variables(),
        &BTreeMap::from([("audience".to_owned(), "devs".to_owned())])
    );
}

#[test]
fn an_object_schema_clones_and_prints_its_schema() {
    let schema = ObjectSchema::<serde_json::Value>::from_json_schema(json!({ "type": "object" }));
    let clone = schema.clone();

    assert_eq!(clone.schema(), schema.schema());
    assert_eq!(
        format!("{schema:?}"),
        r#"ObjectSchema { schema: Object {"type": String("object")} }"#
    );
}

#[tokio::test]
async fn streams_expose_their_meta_and_debug() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .respond_with(text(r#"{"priority": 1, "summary": "x"}"#))
        .mount(&server)
        .await;

    let stream = client.completion_stream("ag_1", "Say hi").await.unwrap();
    assert_eq!(stream.meta().status(), 200);
    let debug = format!("{stream:?}");
    assert!(
        debug.starts_with("CompletionStream { meta: ResponseMeta { status: 200"),
        "{debug}"
    );
    assert!(debug.ends_with(".. }"), "{debug}");
    drop(stream);

    let stream = client
        .object_stream::<Triage>(
            "ag_1",
            "Triage it",
            ObjectSchema::from_json_schema(json!({})),
        )
        .await
        .unwrap();
    assert_eq!(stream.meta().status(), 200);
    let debug = format!("{stream:?}");
    assert!(
        debug.starts_with("ObjectStream { meta: ResponseMeta { status: 200"),
        "{debug}"
    );
    assert!(debug.ends_with(".. }"), "{debug}");
    drop(stream);
}

#[tokio::test]
async fn a_rejected_generation_is_an_api_error() {
    let (server, client) = mock().await;
    Mock::given(method("POST"))
        .and(path("/v1/turns/agents/ag_1/generation"))
        .respond_with(api_error(404, "not_found", "Agent not found."))
        .mount(&server)
        .await;

    let error = client
        .completion_stream("ag_1", "Say hi")
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Api(_)), "{error:?}");
    assert_eq!(error.status(), Some(404));
    assert_eq!(error.code(), Some(&ErrorCode::NotFound));
}
