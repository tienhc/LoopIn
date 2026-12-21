use crate::{ai_client::AiJobs, db::Database, google_auth::GoogleAuth};
use serde::Serialize;
use std::sync::Arc;

type EventSink = dyn Fn(&str, serde_json::Value) + Send + Sync;

#[derive(Clone)]
pub struct Services {
    database: Database,
    google: Arc<GoogleAuth>,
    ai_jobs: Arc<AiJobs>,
    events: Arc<EventSink>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").finish_non_exhaustive()
    }
}

impl Services {
    pub fn new(
        database: Database,
        events: impl Fn(&str, serde_json::Value) + Send + Sync + 'static,
    ) -> Self {
        Self {
            database,
            google: Arc::new(GoogleAuth::default()),
            ai_jobs: Arc::new(AiJobs::default()),
            events: Arc::new(events),
        }
    }
    pub fn db(&self) -> &Database {
        &self.database
    }
    pub fn auth(&self) -> &GoogleAuth {
        &self.google
    }
    pub fn jobs(&self) -> &AiJobs {
        &self.ai_jobs
    }
    pub fn emit(&self, name: &str, payload: impl Serialize) {
        if let Ok(payload) = serde_json::to_value(payload) {
            (self.events)(name, payload);
        }
    }
}
