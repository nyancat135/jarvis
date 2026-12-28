//! In-process backend runtime for the desktop shell.
//!
//! The Rust desktop app serves the HUD and API from `jarvis_core::server`
//! inside the same binary (no child process). A small multi-threaded Tokio
//! runtime lives on a background thread; the UI thread keeps a `Handle` so
//! voice commands (push-to-talk) run inside a Tokio context.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use jarvis_core::server::AppServices;

pub struct Backend {
    /// Tokio runtime handle. Enter it before calling `VoiceService::set_ptt`
    /// from non-async threads.
    pub rt: tokio::runtime::Handle,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Backend {
    /// Signal the HTTP server to stop and wait briefly for the runtime thread.
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.thread.take() {
            let deadline = Instant::now() + Duration::from_millis(900);
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

/// Ask the OS for a free local port, then release it for the HTTP server.
pub fn pick_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| format!("no free local port: {error}"))?;
    let port = listener
        .local_addr()
        .map_err(|error| format!("no local address: {error}"))?
        .port();
    drop(listener);
    Ok(port)
}

/// Start the Tokio runtime + local HTTP/WS server on a background thread.
pub fn start(services: Arc<AppServices>, port: u16) -> Result<Backend, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("jarvis-core")
        .build()
        .map_err(|error| format!("could not start the async runtime: {error}"))?;
    let handle = runtime.handle().clone();
    let (shutdown, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|error| format!("bad local address: {error}"))?;
    let thread = std::thread::Builder::new()
        .name("jarvis-backend".to_string())
        .spawn(move || {
            runtime.block_on(async move {
                if let Err(error) = services.run(addr, shutdown_rx).await {
                    eprintln!("[desktop] local backend stopped: {error:#}");
                }
            });
        })
        .map_err(|error| format!("could not start the backend thread: {error}"))?;
    Ok(Backend {
        rt: handle,
        shutdown: Some(shutdown),
        thread: Some(thread),
    })
}

/// Poll `GET /api/health` with a tiny blocking HTTP/1.1 request until it answers 200.
pub fn wait_for_health(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let request = format!(
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    while Instant::now() < deadline {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(900)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(900)));
            if stream.write_all(request.as_bytes()).is_ok() {
                let mut buffer = [0u8; 160];
                if let Ok(read) = stream.read(&mut buffer) {
                    let head = String::from_utf8_lossy(&buffer[..read]);
                    let first_line = head.lines().next().unwrap_or("");
                    if first_line.starts_with("HTTP/1.1 200") || first_line.starts_with("HTTP/1.0 200") {
                        return true;
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    false
}
