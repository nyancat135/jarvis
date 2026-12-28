use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// Runtime configuration, loaded from environment variables and `.env` files.
#[derive(Clone, Debug)]
pub struct Config {
    pub data_dir: PathBuf,
    pub screenshots_dir: PathBuf,
    pub models_dir: PathBuf,
    pub db_path: PathBuf,
    pub port: u16,
    pub host: String,
    pub extra_origins: Vec<String>,
    pub is_windows: bool,
    pub is_mac: bool,
    pub is_linux: bool,
}

fn load_dotenv() {
    // Load `.env` from the working directory and up to three parent folders.
    // Existing environment variables always win (dotenvy never overrides them).
    let mut dir = env::current_dir().ok();
    for _ in 0..4 {
        let Some(current) = dir else { break };
        let candidate = current.join(".env");
        if candidate.is_file() {
            let _ = dotenvy::from_path(&candidate);
        }
        dir = current.parent().map(Path::to_path_buf);
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl Config {
    pub fn from_env() -> Self {
        load_dotenv();

        let data_dir = match env_non_empty("JARVIS_DATA_DIR") {
            Some(value) => {
                let path = PathBuf::from(value);
                if path.is_absolute() {
                    path
                } else {
                    env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(path)
                }
            }
            None => dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("jarvis"),
        };

        let screenshots_dir = data_dir.join("screenshots");
        let models_dir = data_dir.join("models");
        let db_path = data_dir.join("jarvis.sqlite");
        for dir in [&data_dir, &screenshots_dir, &models_dir] {
            let _ = fs::create_dir_all(dir);
        }

        let port = env_non_empty("PORT")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8787);
        let host = env_non_empty("HOST").unwrap_or_else(|| "127.0.0.1".to_string());
        let extra_origins = env::var("ALLOWED_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        Config {
            data_dir,
            screenshots_dir,
            models_dir,
            db_path,
            port,
            host,
            extra_origins,
            is_windows: cfg!(windows),
            is_mac: cfg!(target_os = "macos"),
            is_linux: cfg!(target_os = "linux"),
        }
    }

    /// Socket address the HTTP server binds to.
    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    pub fn socket_addr(&self) -> Option<SocketAddr> {
        self.bind_addr().parse().ok()
    }
}
