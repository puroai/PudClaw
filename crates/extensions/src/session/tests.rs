use chrono::Utc;
use opencompany_core::{
    CompactionDetails, CompactionEntry, EventBus, ListOptions, MessageContent, MessageEntry,
    MessageRole, QueryOptions, SessionCreatedEvent, SessionDeletedEvent, SessionEntry,
    SessionEvent, SessionMeta, SessionStorage, SessionStore, SortOrder, SubscriptionConfig,
};

use super::{InMemorySessionStorage, InMemorySessionStore, TokioEventBus};

#[test]
fn in_memory_session_store_round_trips_session() {
    let store = InMemorySessionStore::default();
    let session = store
        .create_session(opencompany_core::CreateSessionRequest::new().with_title("demo"))
        .unwrap();

    let loaded = store.get_session(&session.id).unwrap().unwrap();

    assert_eq!(loaded.id, session.id);
    assert_eq!(loaded.title.as_deref(), Some("demo"));
}

#[tokio::test]
async fn in_memory_session_storage_filters_entries() {
    let storage = InMemorySessionStorage::new();
    let session_id = "session-1".to_string();
    let now = Utc::now();

    storage
        .create_session(SessionMeta {
            session_id: session_id.clone(),
            created_at: now,
            updated_at: now,
            entry_count: 0,
            total_tokens: 0,
            parent_session_id: None,
            branch_entry_id: None,
            referenced_resources: Vec::new(),
            extension: None,
        })
        .await
        .unwrap();

    storage
        .append_entries(
            &session_id,
            vec![
                SessionEntry::Message(MessageEntry {
                    id: "m1".to_string(),
                    parent_id: None,
                    timestamp: now,
                    message: MessageContent {
                        role: MessageRole::User,
                        content: Vec::new(),
                        timestamp: None,
                        llm_metadata: None,
                        tool_metadata: None,
                    },
                }),
                SessionEntry::Compaction(CompactionEntry {
                    id: "c1".to_string(),
                    parent_id: Some("m1".to_string()),
                    timestamp: now,
                    summary: "summary".to_string(),
                    first_kept_entry_id: "m1".to_string(),
                    tokens_before: 10,
                    details: CompactionDetails {
                        read_files: Vec::new(),
                        modified_files: Vec::new(),
                        extension: None,
                    },
                    from_hook: false,
                }),
            ],
        )
        .await
        .unwrap();

    let entries = storage
        .get_entries(
            &session_id,
            QueryOptions {
                entry_types: Some(vec![opencompany_core::EntryType::Compaction]),
                sort: SortOrder::Ascending,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(entries.len(), 1);
    assert!(matches!(entries[0], SessionEntry::Compaction(_)));

    let listed = storage.list_sessions(ListOptions::default()).await.unwrap();
    assert_eq!(listed, vec![session_id]);
}

#[tokio::test]
async fn tokio_event_bus_delivers_matching_events() {
    let bus = TokioEventBus::new();
    let mut subscriber = bus
        .subscribe(SubscriptionConfig::default())
        .expect("subscribe");

    bus.publish(SessionEvent::SessionCreated(SessionCreatedEvent {
        session_id: "session-1".to_string(),
        is_spawned: false,
        parent_session_id: None,
        branch_entry_id: None,
        created_at: Utc::now(),
    }))
    .await
    .unwrap();

    assert!(subscriber.has_pending());
    assert!(matches!(
        subscriber.poll_event(),
        Some(SessionEvent::SessionCreated(_))
    ));

    bus.publish(SessionEvent::SessionDeleted(SessionDeletedEvent {
        session_id: "session-1".to_string(),
        deleted_at: Utc::now(),
    }))
    .await
    .unwrap();

    assert_eq!(bus.stats().total_published, 2);
}
