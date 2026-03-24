use crate::ProviderEventKind;

use super::{emit_chunk_events, process_sse_frame, take_next_sse_frame, StreamState};

#[test]
fn take_next_sse_frame_splits_buffer_at_blank_line() {
    let mut buffer = "data: one\n\ndata: two\n\n".to_string();

    let first = take_next_sse_frame(&mut buffer).unwrap();
    let second = take_next_sse_frame(&mut buffer).unwrap();

    assert_eq!(first, "data: one");
    assert_eq!(second, "data: two");
    assert!(buffer.is_empty());
}

#[test]
fn process_sse_frame_emits_text_delta_from_chunk_json() {
    let mut state = StreamState::default();
    let mut events = Vec::new();

    process_sse_frame(
        r#"data: {"id":"chatcmpl-1","model":"demo","choices":[{"index":0,"delta":{"content":"Hello"},"finish_reason":null}]}"#,
        &mut state,
        &mut |event| events.push(event),
    );

    assert_eq!(state.response_text, "Hello");
    assert_eq!(events.len(), 2);
    assert!(matches!(
        events[0].kind,
        ProviderEventKind::ResponseStarted(_)
    ));
    assert!(matches!(events[1].kind, ProviderEventKind::TextDelta(_)));
}

#[test]
fn emit_chunk_events_emits_tool_call_deltas() {
    let mut state = StreamState::default();
    let mut events = Vec::new();
    let chunk = serde_json::from_str(
        r#"{
            "id":"chatcmpl-2",
            "model":"demo",
            "choices":[
                {
                    "index":0,
                    "delta":{
                        "tool_calls":[
                            {
                                "index":0,
                                "id":"call-1",
                                "function":{"name":"search","arguments":"{"}
                            }
                        ]
                    },
                    "finish_reason":null
                }
            ]
        }"#,
    )
    .unwrap();

    emit_chunk_events(chunk, &mut state, &mut |event| events.push(event));

    assert!(events
        .iter()
        .any(|event| matches!(event.kind, ProviderEventKind::ToolCallDelta(_))));
}
