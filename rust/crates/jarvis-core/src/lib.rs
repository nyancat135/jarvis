//! J.A.R.V.I.S. core: local-first assistant backend.
//!
//! The crate is shared by the headless server binary (`jarvis-server`) and the
//! desktop app (`jarvis-desktop`). It mirrors the Node.js backend API so the
//! existing React HUD works unchanged against it.

pub mod actions;
pub mod activity;
pub mod apps;
pub mod assistant;
pub mod config;
pub mod db;
pub mod email;
pub mod events;
pub mod files;
pub mod gmail;
pub mod llm;
pub mod local_tts;
pub mod media;
pub mod server;
pub mod settings;
pub mod setup;
pub mod stt;
pub mod system;
pub mod text;
pub mod tools;
pub mod tts;
pub mod util;
pub mod voice;

use std::sync::Arc;

pub use config::Config;
pub use db::Db;
pub use events::Events;

/// Cheap, cloneable handle passed to every service.
#[derive(Clone)]
pub struct Ctx {
    pub config: Arc<Config>,
    pub db: Arc<Db>,
    pub events: Events,
}

impl Ctx {
    /// Open the database in `config.db_path` and build the shared context.
    pub fn new(config: Config) -> anyhow::Result<Ctx> {
        let db = Db::open(&config.db_path)?;
        Ok(Ctx {
            config: Arc::new(config),
            db: Arc::new(db),
            events: Events::new(),
        })
    }
}
