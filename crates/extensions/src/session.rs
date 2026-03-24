use std::cmp::Ordering;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::{Debug, Formatter};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, Weak};

use async_trait::async_trait;
use chrono::Utc;
use opencompany_core::{
    CreateSessionRequest, EntryType, EventBus, EventBusStats, EventError, EventSubscriber,
    EventTypeFilter, ListOptions, ListSortField, Pagination, QueryOptions, Session, SessionEntry,
    SessionError, SessionEvent, SessionId, SessionMeta, SessionQuery, SessionStats, SessionStatus,
    SessionStorage, SessionStore, SessionSummary, SortOrder, StorageError, SubscriptionConfig,
    TimeRange,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use utils::{IdGenerator, UuidIdGenerator};

pub struct InMemorySessionStore {
    sessions: Mutex<BTreeMap<String, Session>>,
    id_generator: Arc<dyn IdGenerator + Send + Sync>,
}

impl Debug for InMemorySessionStore {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InMemorySessionStore")
            .finish_non_exhaustive()
    }
}

impl InMemorySessionStore {
    pub fn new(id_generator: Arc<dyn IdGenerator + Send + Sync>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            id_generator,
        }
    }

    pub fn from_generator<G>(generator: G) -> Self
    where
        G: IdGenerator + Send + Sync + 'static,
    {
        Self::new(Arc::new(generator))
    }
}

impl Default for InMemorySessionStore {
    fn default() -> Self {
        Self::from_generator(UuidIdGenerator::new())
    }
}

impl SessionStore for InMemorySessionStore {
    fn create_session(&self, request: CreateSessionRequest) -> Result<Session, SessionError> {
        let session = build_session(request, &*self.id_generator)?;
        self.sessions
            .lock()
            .unwrap()
            .insert(session.id.as_str().to_string(), session.clone());
        Ok(session)
    }

    fn get_session(&self, session_id: &SessionId) -> Result<Option<Session>, SessionError> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .get(session_id.as_str())
            .cloned())
    }

    fn save_session(&self, session: Session) -> Result<(), SessionError> {
        self.sessions
            .lock()
            .unwrap()
            .insert(session.id.as_str().to_string(), session);
        Ok(())
    }

    fn delete_session(&self, session_id: &SessionId) -> Result<(), SessionError> {
        self.sessions.lock().unwrap().remove(session_id.as_str());
        Ok(())
    }

    fn list_sessions(&self, query: SessionQuery) -> Result<Vec<SessionSummary>, SessionError> {
        let mut sessions = self
            .sessions
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect::<Vec<_>>();

        if let Some(status) = query.status {
            sessions.retain(|session| session.status == status);
        }

        let mut summaries = sessions
            .iter()
            .map(SessionSummary::from_session)
            .collect::<Vec<_>>();
        summaries.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));

        if let Some(limit) = query.limit {
            summaries.truncate(limit);
        }

        Ok(summaries)
    }
}

pub struct FileSessionStore {
    path: PathBuf,
    id_generator: Arc<dyn IdGenerator + Send + Sync>,
    lock: Mutex<()>,
}

impl Debug for FileSessionStore {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileSessionStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl FileSessionStore {
    pub fn open(
        path: impl Into<PathBuf>,
        id_generator: Arc<dyn IdGenerator + Send + Sync>,
    ) -> Result<Self, SessionError> {
        let path = path.into();
        ensure_parent_directory(&path).map_err(io_session_error)?;
        Ok(Self {
            path,
            id_generator,
            lock: Mutex::new(()),
        })
    }

    fn load_all(&self) -> Result<BTreeMap<String, Session>, SessionError> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }

        let contents = fs::read_to_string(&self.path).map_err(io_session_error)?;
        if contents.trim().is_empty() {
            return Ok(BTreeMap::new());
        }

        serde_json::from_str(&contents).map_err(json_session_error)
    }

    fn save_all(&self, sessions: &BTreeMap<String, Session>) -> Result<(), SessionError> {
        let payload = serde_json::to_string_pretty(sessions).map_err(json_session_error)?;
        fs::write(&self.path, payload).map_err(io_session_error)
    }
}

impl SessionStore for FileSessionStore {
    fn create_session(&self, request: CreateSessionRequest) -> Result<Session, SessionError> {
        let _guard = self.lock.lock().unwrap();
        let mut sessions = self.load_all()?;
        let session = build_session(request, &*self.id_generator)?;
        sessions.insert(session.id.as_str().to_string(), session.clone());
        self.save_all(&sessions)?;
        Ok(session)
    }

    fn get_session(&self, session_id: &SessionId) -> Result<Option<Session>, SessionError> {
        let _guard = self.lock.lock().unwrap();
        let sessions = self.load_all()?;
        Ok(sessions.get(session_id.as_str()).cloned())
    }

    fn save_session(&self, session: Session) -> Result<(), SessionError> {
        let _guard = self.lock.lock().unwrap();
        let mut sessions = self.load_all()?;
        sessions.insert(session.id.as_str().to_string(), session);
        self.save_all(&sessions)
    }

    fn delete_session(&self, session_id: &SessionId) -> Result<(), SessionError> {
        let _guard = self.lock.lock().unwrap();
        let mut sessions = self.load_all()?;
        sessions.remove(session_id.as_str());
        self.save_all(&sessions)
    }

    fn list_sessions(&self, query: SessionQuery) -> Result<Vec<SessionSummary>, SessionError> {
        let _guard = self.lock.lock().unwrap();
        let mut sessions = self.load_all()?.into_values().collect::<Vec<_>>();

        if let Some(status) = query.status {
            sessions.retain(|session| session.status == status);
        }

        let mut summaries = sessions
            .iter()
            .map(SessionSummary::from_session)
            .collect::<Vec<_>>();
        summaries.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));

        if let Some(limit) = query.limit {
            summaries.truncate(limit);
        }

        Ok(summaries)
    }
}

pub struct SqliteSessionStore {
    connection: Mutex<Connection>,
    id_generator: Arc<dyn IdGenerator + Send + Sync>,
}

impl Debug for SqliteSessionStore {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteSessionStore").finish_non_exhaustive()
    }
}

impl SqliteSessionStore {
    pub fn open(
        path: impl AsRef<Path>,
        id_generator: Arc<dyn IdGenerator + Send + Sync>,
    ) -> Result<Self, SessionError> {
        ensure_parent_directory(path.as_ref()).map_err(io_session_error)?;
        let connection = Connection::open(path).map_err(db_session_error)?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                    id TEXT PRIMARY KEY,
                    title TEXT,
                    status TEXT NOT NULL,
                    payload TEXT NOT NULL
                );",
            )
            .map_err(db_session_error)?;

        Ok(Self {
            connection: Mutex::new(connection),
            id_generator,
        })
    }
}

impl SessionStore for SqliteSessionStore {
    fn create_session(&self, request: CreateSessionRequest) -> Result<Session, SessionError> {
        let session = build_session(request, &*self.id_generator)?;
        self.save_session(session.clone())?;
        Ok(session)
    }

    fn get_session(&self, session_id: &SessionId) -> Result<Option<Session>, SessionError> {
        let connection = self.connection.lock().unwrap();
        connection
            .query_row(
                "SELECT payload FROM sessions WHERE id = ?1",
                params![session_id.as_str()],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(db_session_error)?
            .map(|payload| serde_json::from_str(&payload).map_err(json_session_error))
            .transpose()
    }

    fn save_session(&self, session: Session) -> Result<(), SessionError> {
        let payload = serde_json::to_string(&session).map_err(json_session_error)?;
        let connection = self.connection.lock().unwrap();
        connection
            .execute(
                "INSERT INTO sessions (id, title, status, payload)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                    title = excluded.title,
                    status = excluded.status,
                    payload = excluded.payload",
                params![
                    session.id.as_str(),
                    session.title,
                    format!("{:?}", session.status),
                    payload
                ],
            )
            .map_err(db_session_error)?;
        Ok(())
    }

    fn delete_session(&self, session_id: &SessionId) -> Result<(), SessionError> {
        let connection = self.connection.lock().unwrap();
        connection
            .execute(
                "DELETE FROM sessions WHERE id = ?1",
                params![session_id.as_str()],
            )
            .map_err(db_session_error)?;
        Ok(())
    }

    fn list_sessions(&self, query: SessionQuery) -> Result<Vec<SessionSummary>, SessionError> {
        let connection = self.connection.lock().unwrap();
        let mut statement = connection
            .prepare("SELECT payload FROM sessions")
            .map_err(db_session_error)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_session_error)?;

        let mut sessions = Vec::new();
        for row in rows {
            let payload = row.map_err(db_session_error)?;
            let session = serde_json::from_str::<Session>(&payload).map_err(json_session_error)?;
            sessions.push(session);
        }

        if let Some(status) = query.status {
            sessions.retain(|session| session.status == status);
        }

        let mut summaries = sessions
            .iter()
            .map(SessionSummary::from_session)
            .collect::<Vec<_>>();
        summaries.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));

        if let Some(limit) = query.limit {
            summaries.truncate(limit);
        }

        Ok(summaries)
    }
}

#[derive(Debug)]
pub struct InMemorySessionStorage {
    sessions: Mutex<BTreeMap<String, StoredSessionRecord>>,
}

impl InMemorySessionStorage {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
        }
    }
}

impl Default for InMemorySessionStorage {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl SessionStorage for InMemorySessionStorage {
    async fn create_session(&self, meta: SessionMeta) -> Result<(), StorageError> {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.contains_key(&meta.session_id) {
            return Err(StorageError::Validation(format!(
                "session already exists: {}",
                meta.session_id
            )));
        }

        sessions.insert(meta.session_id.clone(), StoredSessionRecord::new(meta));
        Ok(())
    }

    async fn append_entry(
        &self,
        session_id: &str,
        entry: SessionEntry,
    ) -> Result<(), StorageError> {
        self.append_entries(session_id, vec![entry]).await
    }

    async fn append_entries(
        &self,
        session_id: &str,
        entries: Vec<SessionEntry>,
    ) -> Result<(), StorageError> {
        let mut sessions = self.sessions.lock().unwrap();
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        record.append_entries(entries)?;
        Ok(())
    }

    async fn get_entries(
        &self,
        session_id: &str,
        options: QueryOptions,
    ) -> Result<Vec<SessionEntry>, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        let record = sessions
            .get(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        Ok(record.filtered_entries(options))
    }

    async fn get_entry(
        &self,
        session_id: &str,
        entry_id: &str,
    ) -> Result<Option<SessionEntry>, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        let record = sessions
            .get(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        Ok(record
            .entries
            .iter()
            .find(|entry| entry.id() == entry_id)
            .cloned())
    }

    async fn get_meta(&self, session_id: &str) -> Result<SessionMeta, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        sessions
            .get(session_id)
            .map(|record| record.meta.clone())
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))
    }

    async fn update_meta(&self, session_id: &str, meta: SessionMeta) -> Result<(), StorageError> {
        let mut sessions = self.sessions.lock().unwrap();
        let record = sessions
            .get_mut(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        record.meta = meta;
        record.refresh_meta();
        Ok(())
    }

    async fn delete_session(&self, session_id: &str) -> Result<(), StorageError> {
        self.sessions.lock().unwrap().remove(session_id);
        Ok(())
    }

    async fn list_sessions(&self, options: ListOptions) -> Result<Vec<String>, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        Ok(filter_listed_session_ids(sessions.values(), options))
    }

    async fn find_sessions_with_resource(
        &self,
        resource_locator: &str,
    ) -> Result<Vec<String>, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        Ok(sessions
            .values()
            .filter(|record| {
                record
                    .meta
                    .referenced_resources
                    .iter()
                    .any(|resource| resource == resource_locator)
            })
            .map(|record| record.meta.session_id.clone())
            .collect())
    }

    async fn get_stats(&self, session_id: &str) -> Result<SessionStats, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        sessions
            .get(session_id)
            .map(StoredSessionRecord::stats)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))
    }
}

#[derive(Debug)]
pub struct SqliteSessionStorage {
    connection: Mutex<Connection>,
}

impl SqliteSessionStorage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        ensure_parent_directory(path.as_ref()).map_err(io_storage_error)?;
        let connection = Connection::open(path).map_err(db_storage_error)?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS session_storage (
                    session_id TEXT PRIMARY KEY,
                    meta_json TEXT NOT NULL,
                    entries_json TEXT NOT NULL
                );",
            )
            .map_err(db_storage_error)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn load_record(&self, session_id: &str) -> Result<Option<StoredSessionRecord>, StorageError> {
        let connection = self.connection.lock().unwrap();
        let row = connection
            .query_row(
                "SELECT meta_json, entries_json FROM session_storage WHERE session_id = ?1",
                params![session_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(db_storage_error)?;

        row.map(|(meta_json, entries_json)| {
            let meta = serde_json::from_str(&meta_json)?;
            let entries = serde_json::from_str(&entries_json)?;
            Ok(StoredSessionRecord { meta, entries })
        })
        .transpose()
    }

    fn save_record(&self, record: &StoredSessionRecord) -> Result<(), StorageError> {
        let meta_json = serde_json::to_string(&record.meta)?;
        let entries_json = serde_json::to_string(&record.entries)?;
        let connection = self.connection.lock().unwrap();
        connection
            .execute(
                "INSERT INTO session_storage (session_id, meta_json, entries_json)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(session_id) DO UPDATE SET
                    meta_json = excluded.meta_json,
                    entries_json = excluded.entries_json",
                params![record.meta.session_id, meta_json, entries_json],
            )
            .map_err(db_storage_error)?;
        Ok(())
    }
}

#[async_trait]
impl SessionStorage for SqliteSessionStorage {
    async fn create_session(&self, meta: SessionMeta) -> Result<(), StorageError> {
        if self.load_record(&meta.session_id)?.is_some() {
            return Err(StorageError::Validation(format!(
                "session already exists: {}",
                meta.session_id
            )));
        }
        self.save_record(&StoredSessionRecord::new(meta))
    }

    async fn append_entry(
        &self,
        session_id: &str,
        entry: SessionEntry,
    ) -> Result<(), StorageError> {
        self.append_entries(session_id, vec![entry]).await
    }

    async fn append_entries(
        &self,
        session_id: &str,
        entries: Vec<SessionEntry>,
    ) -> Result<(), StorageError> {
        let mut record = self
            .load_record(session_id)?
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        record.append_entries(entries)?;
        self.save_record(&record)
    }

    async fn get_entries(
        &self,
        session_id: &str,
        options: QueryOptions,
    ) -> Result<Vec<SessionEntry>, StorageError> {
        let record = self
            .load_record(session_id)?
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        Ok(record.filtered_entries(options))
    }

    async fn get_entry(
        &self,
        session_id: &str,
        entry_id: &str,
    ) -> Result<Option<SessionEntry>, StorageError> {
        let record = self
            .load_record(session_id)?
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        Ok(record
            .entries
            .iter()
            .find(|entry| entry.id() == entry_id)
            .cloned())
    }

    async fn get_meta(&self, session_id: &str) -> Result<SessionMeta, StorageError> {
        self.load_record(session_id)?
            .map(|record| record.meta)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))
    }

    async fn update_meta(&self, session_id: &str, meta: SessionMeta) -> Result<(), StorageError> {
        let mut record = self
            .load_record(session_id)?
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        record.meta = meta;
        record.refresh_meta();
        self.save_record(&record)
    }

    async fn delete_session(&self, session_id: &str) -> Result<(), StorageError> {
        let connection = self.connection.lock().unwrap();
        connection
            .execute(
                "DELETE FROM session_storage WHERE session_id = ?1",
                params![session_id],
            )
            .map_err(db_storage_error)?;
        Ok(())
    }

    async fn list_sessions(&self, options: ListOptions) -> Result<Vec<String>, StorageError> {
        let connection = self.connection.lock().unwrap();
        let mut statement = connection
            .prepare("SELECT meta_json, entries_json FROM session_storage")
            .map_err(db_storage_error)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(db_storage_error)?;

        let mut records = Vec::new();
        for row in rows {
            let (meta_json, entries_json) = row.map_err(db_storage_error)?;
            records.push(StoredSessionRecord {
                meta: serde_json::from_str(&meta_json)?,
                entries: serde_json::from_str(&entries_json)?,
            });
        }

        Ok(filter_listed_session_ids(records.iter(), options))
    }

    async fn find_sessions_with_resource(
        &self,
        resource_locator: &str,
    ) -> Result<Vec<String>, StorageError> {
        let connection = self.connection.lock().unwrap();
        let mut statement = connection
            .prepare("SELECT meta_json FROM session_storage")
            .map_err(db_storage_error)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_storage_error)?;

        let mut matches = Vec::new();
        for row in rows {
            let meta_json = row.map_err(db_storage_error)?;
            let meta: SessionMeta = serde_json::from_str(&meta_json)?;
            if meta
                .referenced_resources
                .iter()
                .any(|resource| resource == resource_locator)
            {
                matches.push(meta.session_id);
            }
        }

        Ok(matches)
    }

    async fn get_stats(&self, session_id: &str) -> Result<SessionStats, StorageError> {
        self.load_record(session_id)?
            .map(|record| record.stats())
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))
    }
}

#[derive(Debug, Default)]
pub struct TokioEventBus {
    subscribers: Mutex<Vec<SubscriberState>>,
    stats: Mutex<EventBusStats>,
    generation: AtomicUsize,
}

impl TokioEventBus {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl EventBus for TokioEventBus {
    async fn publish(&self, event: SessionEvent) -> Result<usize, EventError> {
        let mut delivered = 0usize;
        let mut dropped = 0u64;
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|subscriber| subscriber.queue.upgrade().is_some());

        for subscriber in subscribers.iter() {
            let Some(queue) = subscriber.queue.upgrade() else {
                continue;
            };

            if !matches_subscription(&subscriber.config, &event) {
                continue;
            }

            let mut queue = queue.lock().unwrap();
            if queue.len() >= subscriber.config.channel_capacity {
                dropped += 1;
                continue;
            }

            queue.push_back(event.clone());
            delivered += 1;
        }

        let active_subscribers = subscribers.len();
        drop(subscribers);

        let mut stats = self.stats.lock().unwrap();
        stats.total_published += 1;
        stats.total_delivered += delivered as u64;
        stats.total_dropped += dropped;
        stats.active_subscribers = active_subscribers;

        Ok(delivered)
    }

    fn subscribe(
        &self,
        config: SubscriptionConfig,
    ) -> Result<Box<dyn EventSubscriber>, EventError> {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let id = self.generation.fetch_add(1, AtomicOrdering::Relaxed);
        self.subscribers.lock().unwrap().push(SubscriberState {
            _id: id,
            config,
            queue: Arc::downgrade(&queue),
        });
        self.stats.lock().unwrap().active_subscribers = self.subscriber_count();

        Ok(Box::new(TokioEventSubscriber { queue }))
    }

    fn unsubscribe(&self, _subscriber: &dyn EventSubscriber) -> Result<(), EventError> {
        self.subscribers
            .lock()
            .unwrap()
            .retain(|subscriber| subscriber.queue.strong_count() > 0);
        self.stats.lock().unwrap().active_subscribers = self.subscriber_count();
        Ok(())
    }

    fn subscriber_count(&self) -> usize {
        self.subscribers
            .lock()
            .unwrap()
            .iter()
            .filter(|subscriber| subscriber.queue.strong_count() > 0)
            .count()
    }

    fn stats(&self) -> EventBusStats {
        let mut stats = self.stats.lock().unwrap().clone();
        stats.active_subscribers = self.subscriber_count();
        stats
    }
}

#[derive(Debug)]
struct TokioEventSubscriber {
    queue: Arc<Mutex<VecDeque<SessionEvent>>>,
}

impl EventSubscriber for TokioEventSubscriber {
    fn poll_event(&mut self) -> Option<SessionEvent> {
        self.queue.lock().unwrap().pop_front()
    }

    fn has_pending(&self) -> bool {
        !self.queue.lock().unwrap().is_empty()
    }

    fn pending_count(&self) -> usize {
        self.queue.lock().unwrap().len()
    }
}

#[derive(Debug)]
struct SubscriberState {
    _id: usize,
    config: SubscriptionConfig,
    queue: Weak<Mutex<VecDeque<SessionEvent>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSessionRecord {
    meta: SessionMeta,
    entries: Vec<SessionEntry>,
}

impl StoredSessionRecord {
    fn new(meta: SessionMeta) -> Self {
        Self {
            meta,
            entries: Vec::new(),
        }
    }

    fn append_entries(&mut self, new_entries: Vec<SessionEntry>) -> Result<(), StorageError> {
        if new_entries.is_empty() {
            return Ok(());
        }

        let mut known_ids = self
            .entries
            .iter()
            .map(|entry| entry.id().to_string())
            .collect::<Vec<_>>();

        for entry in &new_entries {
            if let Some(parent_id) = entry.parent_id() {
                if !known_ids.iter().any(|id| id == parent_id) {
                    return Err(StorageError::InvalidParent(parent_id.to_string()));
                }
            }

            known_ids.push(entry.id().to_string());
        }

        self.entries.extend(new_entries);
        self.refresh_meta();
        Ok(())
    }

    fn refresh_meta(&mut self) {
        self.meta.entry_count = self.entries.len();
        self.meta.total_tokens = total_tokens(&self.entries);
        self.meta.updated_at = Utc::now();
    }

    fn filtered_entries(&self, options: QueryOptions) -> Vec<SessionEntry> {
        let mut entries = self.entries.clone();

        if let Some(TimeRange { start, end }) = options.time_range {
            entries.retain(|entry| {
                let timestamp = entry.timestamp();
                timestamp >= start && timestamp <= end
            });
        }

        if let Some(roles) = options.roles {
            entries.retain(|entry| match entry {
                SessionEntry::Message(message) => roles.contains(&message.message.role),
                SessionEntry::Stop(_) => false,
                SessionEntry::Compaction(_) => false,
            });
        }

        if let Some(entry_types) = options.entry_types {
            entries.retain(|entry| {
                entry_types
                    .iter()
                    .any(|entry_type| entry_matches_type(entry, entry_type))
            });
        }

        entries.sort_by(|left, right| left.timestamp().cmp(&right.timestamp()));
        if options.sort == SortOrder::Descending {
            entries.reverse();
        }

        if let Some(Pagination { limit, offset }) = options.pagination {
            entries = entries.into_iter().skip(offset).take(limit).collect();
        }

        entries
    }

    fn stats(&self) -> SessionStats {
        let total_entries = self.entries.len();
        let message_count = self
            .entries
            .iter()
            .filter(|entry| matches!(entry, SessionEntry::Message(_)))
            .count();
        let compaction_count = self
            .entries
            .iter()
            .filter(|entry| matches!(entry, SessionEntry::Compaction(_)))
            .count();
        let first_entry_at = self.entries.iter().map(SessionEntry::timestamp).min();
        let last_entry_at = self.entries.iter().map(SessionEntry::timestamp).max();

        SessionStats {
            total_entries,
            message_count,
            compaction_count,
            total_tokens: total_tokens(&self.entries),
            resource_count: self.meta.referenced_resources.len(),
            first_entry_at,
            last_entry_at,
        }
    }
}

fn build_session(
    request: CreateSessionRequest,
    id_generator: &dyn IdGenerator,
) -> Result<Session, SessionError> {
    let session_id = match request.session_id {
        Some(session_id) => session_id,
        None => SessionId::new(id_generator.generate_id()?),
    };

    Ok(Session {
        id: session_id,
        title: request.title,
        status: SessionStatus::Active,
        messages: Vec::new(),
        metadata: request.metadata,
    })
}

fn filter_listed_session_ids<'a>(
    records: impl IntoIterator<Item = &'a StoredSessionRecord>,
    options: ListOptions,
) -> Vec<String> {
    let mut metas = records
        .into_iter()
        .map(|record| record.meta.clone())
        .collect::<Vec<_>>();

    if let Some(created_after) = options.filter_created_after {
        metas.retain(|meta| meta.created_at > created_after);
    }

    metas.sort_by(|left, right| {
        compare_session_meta(left, right, options.sort_by, options.sort_order)
    });

    if let Some(Pagination { limit, offset }) = options.pagination {
        metas = metas.into_iter().skip(offset).take(limit).collect();
    }

    metas.into_iter().map(|meta| meta.session_id).collect()
}

fn compare_session_meta(
    left: &SessionMeta,
    right: &SessionMeta,
    sort_by: ListSortField,
    sort_order: SortOrder,
) -> Ordering {
    let ordering = match sort_by {
        ListSortField::CreatedAt => left.created_at.cmp(&right.created_at),
        ListSortField::UpdatedAt => left.updated_at.cmp(&right.updated_at),
        ListSortField::EntryCount => left.entry_count.cmp(&right.entry_count),
        ListSortField::SessionId => left.session_id.cmp(&right.session_id),
    };

    if sort_order == SortOrder::Descending {
        ordering.reverse()
    } else {
        ordering
    }
}

fn entry_matches_type(entry: &SessionEntry, entry_type: &EntryType) -> bool {
    match (entry, entry_type) {
        (SessionEntry::Stop(_), EntryType::Stop) => true,
        (SessionEntry::Compaction(_), EntryType::Compaction) => true,
        (SessionEntry::Message(message), EntryType::Message { role }) => {
            &message.message.role == role
        }
        _ => false,
    }
}

fn total_tokens(entries: &[SessionEntry]) -> u64 {
    let has_stop_entries = entries.iter().any(|entry| matches!(entry, SessionEntry::Stop(_)));
    entries
        .iter()
        .filter_map(|entry| match entry {
            SessionEntry::Stop(entry) => entry
                .usage
                .as_ref()
                .map(|usage| usage.total_tokens as u64),
            SessionEntry::Message(message) => message
                .message
                .llm_metadata
                .as_ref()
                .and_then(|metadata| (!has_stop_entries).then_some(metadata))
                .and_then(|metadata| metadata.usage.as_ref())
                .map(|usage| usage.total_tokens as u64),
            SessionEntry::Compaction(_) => None,
        })
        .sum()
}

fn matches_subscription(config: &SubscriptionConfig, event: &SessionEvent) -> bool {
    if let Some(session_ids) = &config.session_ids {
        let Some(event_session_id) = event_session_id(event) else {
            return false;
        };
        if !session_ids
            .iter()
            .any(|session_id| session_id == event_session_id)
        {
            return false;
        }
    }

    match &config.event_types {
        None => true,
        Some(filters)
            if filters
                .iter()
                .any(|filter| matches!(filter, EventTypeFilter::All)) =>
        {
            true
        }
        Some(filters) => filters
            .iter()
            .any(|filter| event_matches_filter(filter, event)),
    }
}

fn event_session_id(event: &SessionEvent) -> Option<&str> {
    match event {
        SessionEvent::SessionCreated(payload) => Some(&payload.session_id),
        SessionEvent::EntryAppended(payload) => Some(&payload.session_id),
        SessionEvent::ResourceAttached(payload) => Some(&payload.session_id),
        SessionEvent::SessionCompacted(payload) => Some(&payload.session_id),
        SessionEvent::SessionDeleted(payload) => Some(&payload.session_id),
    }
}

fn event_matches_filter(filter: &EventTypeFilter, event: &SessionEvent) -> bool {
    matches!(
        (filter, event),
        (
            EventTypeFilter::SessionCreated,
            SessionEvent::SessionCreated(_)
        ) | (
            EventTypeFilter::EntryAppended,
            SessionEvent::EntryAppended(_)
        ) | (
            EventTypeFilter::ResourceAttached,
            SessionEvent::ResourceAttached(_)
        ) | (
            EventTypeFilter::SessionCompacted,
            SessionEvent::SessionCompacted(_)
        ) | (
            EventTypeFilter::SessionDeleted,
            SessionEvent::SessionDeleted(_)
        )
    )
}

fn ensure_parent_directory(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    Ok(())
}

fn io_session_error(error: std::io::Error) -> SessionError {
    SessionError::Io(error.to_string())
}

fn json_session_error(error: serde_json::Error) -> SessionError {
    SessionError::Serialization(error.to_string())
}

fn db_session_error(error: rusqlite::Error) -> SessionError {
    SessionError::Database(error.to_string())
}

fn io_storage_error(error: std::io::Error) -> StorageError {
    StorageError::Io(error.to_string())
}

fn db_storage_error(error: rusqlite::Error) -> StorageError {
    StorageError::Io(error.to_string())
}

#[cfg(test)]
mod tests;
