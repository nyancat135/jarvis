//! J.A.R.V.I.S. desktop shell (Rust edition) for Linux and Windows.
//!
//! The whole app is one binary: `jarvis-core` serves the HUD and API on a free
//! local port inside this process, and this shell adds what Electron adds in
//! the Node edition:
//!   - a main HUD window that hides to the tray when closed
//!   - a tray icon with Show / push-to-talk info / Start on login / Quit
//!   - global hold-to-talk through a native keyboard hook (`rdev`)
//!   - "Start on login" (XDG autostart on Linux, registry Run key on Windows)
//!   - a hidden microphone-capture webview (`/voice-capture.html`) that feeds
//!     the backend's local Whisper voice input even when the HUD is hidden
//!   - the `window.jarvisDesktop` bridge the React HUD expects

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod bridge;
mod hotkey;
mod png_icon;
mod runtime;
mod tray;

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Icon, Window, WindowBuilder};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use wry::{PermissionKind, PermissionResponse, WebView, WebViewBuilder};

use jarvis_core::server::AppServices;
use jarvis_core::settings::get_full_settings;
use jarvis_core::{Config, Ctx};

use autostart::DesktopSettings;
use bridge::IpcRequest;
use hotkey::HotkeyHandle;

const APP_NAME: &str = "J.A.R.V.I.S.";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const ICON_PNG: &[u8] = include_bytes!("../../../../desktop/assets/icon.png");
const TRAY_PNG: &[u8] = include_bytes!("../../../../desktop/assets/tray.png");

#[derive(Debug, Clone)]
enum UserEvent {
    ShowWindow,
    Menu(String),
    Ipc(IpcRequest),
}

struct DesktopState {
    services: Arc<AppServices>,
    backend: runtime::Backend,
    data_dir: PathBuf,
    exe_path: PathBuf,
    base_url: String,
    port: u16,
    platform: &'static str,
    desktop_settings: DesktopSettings,
    hotkey_label: String,
    hotkey: HotkeyHandle,
    ptt_mode: String,
    main_window: Option<Window>,
    main_webview: Option<WebView>,
    capture_window: Option<Window>,
    capture_webview: Option<WebView>,
    tray: Option<tray::Tray>,
    start_hidden: bool,
    quitting: bool,
    cleaned: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("[desktop] start failed: {error:#}");
        std::process::exit(1);
    }
}

fn log_line(data_dir: Option<&Path>, message: &str) {
    eprintln!("[desktop] {message}");
    if let Some(dir) = data_dir {
        let line = format!("[{}] {message}\n", jarvis_core::util::now_iso());
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(dir.join("desktop.log")) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

fn run() -> anyhow::Result<()> {
    let start_hidden = std::env::args().any(|arg| arg == "--hidden");

    let mut config = Config::from_env();
    let port = runtime::pick_port().map_err(anyhow::Error::msg)?;
    config.port = port;
    config.host = "127.0.0.1".to_string();
    let data_dir = config.data_dir.clone();
    let ctx = Ctx::new(config)?;
    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("jarvis-desktop"));

    // Keep the login item in sync with the saved preference on every launch.
    let desktop_settings = autostart::read_settings(&data_dir);
    if let Err(error) = autostart::apply_login_item(desktop_settings.launch_at_login, &exe_path) {
        log_line(Some(&data_dir), &format!("start on login could not be updated: {error}"));
    }
    if let Err(error) = autostart::write_settings(&data_dir, &desktop_settings) {
        log_line(Some(&data_dir), &format!("could not write desktop settings: {error}"));
    }

    let hotkey_label = {
        let raw = get_full_settings(&ctx.db).ptt_hotkey;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            "Ctrl+Shift+Space".to_string()
        } else {
            trimmed.to_string()
        }
    };

    let services = AppServices::new(ctx.clone());
    let mut backend_slot = Some(runtime::start(services.clone(), port).map_err(anyhow::Error::msg)?);
    if runtime::wait_for_health(port, Duration::from_secs(20)) {
        log_line(Some(&data_dir), &format!("local backend online at http://127.0.0.1:{port}"));
    } else {
        log_line(
            Some(&data_dir),
            "the local backend did not answer /api/health in time; opening the HUD anyway",
        );
    }

    let backend_rt = backend_slot
        .as_ref()
        .map(|backend| backend.rt.clone())
        .ok_or_else(|| anyhow::anyhow!("local backend runtime is missing"))?;
    // Global hold-to-talk. Calls into VoiceService enter the backend Tokio runtime.
    let hotkey = hotkey::start_listener(services.voice(), backend_rt, &hotkey_label);
    let ptt_mode = hotkey.mode();
    if ptt_mode == "unavailable" {
        log_line(
            Some(&data_dir),
            "global push-to-talk hotkey could not start; use the microphone button in the HUD or type your command",
        );
    }
    let platform = bridge::platform_name();
    let base_url = format!("http://127.0.0.1:{port}");

    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    let event_loop = builder.build();
    let proxy = event_loop.create_proxy();
    install_global_handlers(proxy.clone());

    let mut state: Option<DesktopState> = None;
    let mut initialized = false;

    event_loop.run(move |event, elwt, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) if !initialized => {
                initialized = true;
                let Some(backend) = backend_slot.take() else {
                    return;
                };
                let mut desktop = DesktopState {
                    services: services.clone(),
                    backend,
                    data_dir: data_dir.clone(),
                    exe_path: exe_path.clone(),
                    base_url: base_url.clone(),
                    port,
                    platform,
                    desktop_settings: desktop_settings.clone(),
                    hotkey_label: hotkey_label.clone(),
                    hotkey: hotkey.clone(),
                    ptt_mode: ptt_mode.clone(),
                    main_window: None,
                    main_webview: None,
                    capture_window: None,
                    capture_webview: None,
                    tray: None,
                    start_hidden,
                    quitting: false,
                    cleaned: false,
                };
                match create_desktop(&mut desktop, elwt, proxy.clone()) {
                    Ok(()) => {
                        log_line(Some(&desktop.data_dir), "J.A.R.V.I.S. desktop ready");
                        state = Some(desktop);
                    }
                    Err(error) => {
                        log_line(
                            Some(&desktop.data_dir),
                            &format!("could not create the desktop windows: {error:#}"),
                        );
                        shutdown(&mut desktop);
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(user_event) => {
                if let Some(desktop) = state.as_mut() {
                    match user_event {
                        UserEvent::ShowWindow => show_main_window(desktop),
                        UserEvent::Menu(id) => handle_menu(desktop, &id, control_flow),
                        UserEvent::Ipc(request) => handle_ipc(desktop, request),
                    }
                }
            }
            Event::WindowEvent { window_id, event, .. } => {
                if let Some(desktop) = state.as_mut() {
                    if matches!(event, WindowEvent::CloseRequested) {
                        let is_main = desktop.main_window.as_ref().map(|window| window.id()) == Some(window_id);
                        let is_capture =
                            desktop.capture_window.as_ref().map(|window| window.id()) == Some(window_id);
                        if is_main {
                            if desktop.tray.is_some() && !desktop.quitting {
                                // Closing the window hides it to the tray, like the Electron shell.
                                if let Some(window) = &desktop.main_window {
                                    window.set_visible(false);
                                }
                            } else {
                                request_quit(desktop, control_flow);
                            }
                        } else if is_capture {
                            // The hidden microphone worker must stay alive while the app runs.
                            if let Some(window) = &desktop.capture_window {
                                window.set_visible(false);
                            }
                        }
                    }
                }
            }
            Event::LoopDestroyed => {
                if let Some(desktop) = state.as_mut() {
                    shutdown(desktop);
                }
                if let Some(mut backend) = backend_slot.take() {
                    backend.shutdown();
                }
            }
            _ => {}
        }
    });
}

/* ── Startup helpers ──────────────────────────────────────────────────────── */

fn install_global_handlers(proxy: EventLoopProxy<UserEvent>) {
    let menu_proxy = proxy.clone();
    let _ = MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::Menu(event.id.0));
    })));
    let tray_proxy = proxy;
    let _ = TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tray_proxy.send_event(UserEvent::ShowWindow);
        }
    }));
}

fn create_desktop<T: 'static>(
    state: &mut DesktopState,
    elwt: &EventLoopWindowTarget<T>,
    proxy: EventLoopProxy<UserEvent>,
) -> anyhow::Result<()> {
    let window_icon = png_icon::decode_png(ICON_PNG)
        .ok()
        .and_then(|image| Icon::from_rgba(image.rgba, image.width, image.height).ok());

    /* ── Main HUD window ──────────────────────────────────────────────────── */
    let main_window = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_inner_size(LogicalSize::new(1440.0, 920.0))
        .with_min_inner_size(LogicalSize::new(980.0, 680.0))
        .with_background_color((3, 7, 13, 255))
        .with_visible(false)
        .with_window_icon(window_icon)
        .build(elwt)?;

    let script = bridge::initialization_script(state.platform);
    let base_url = state.base_url.clone();
    let navigation_base = base_url.clone();
    let ipc_proxy = proxy;
    let main_builder = WebViewBuilder::new()
        .with_url(base_url.as_str())
        .with_autoplay(true)
        .with_background_color((3, 7, 13, 255))
        .with_initialization_script(script)
        .with_ipc_handler(move |request| {
            if let Some(parsed) = bridge::parse_ipc(request.body()) {
                let _ = ipc_proxy.send_event(UserEvent::Ipc(parsed));
            }
        })
        .with_permission_handler(|kind: PermissionKind| match kind {
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .with_navigation_handler(move |url: String| {
            if url.starts_with(&navigation_base) || url == "about:blank" {
                return true;
            }
            if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                let _ = open::that_detached(url.as_str());
            }
            false
        });
    // Both webviews must use the same browser arguments when they share a data
    // folder, so the capture window gets the same flags as the HUD.
    let main_builder = apply_windows_webview_args(main_builder);
    let main_webview = build_webview(main_builder, &main_window)?;
    if !state.start_hidden {
        main_window.set_visible(true);
        main_window.set_focus();
    }
    state.main_window = Some(main_window);
    state.main_webview = Some(main_webview);

    /* ── Hidden microphone capture window ─────────────────────────────────── */
    let capture_window = WindowBuilder::new()
        .with_title("J.A.R.V.I.S. voice capture")
        .with_inner_size(LogicalSize::new(320.0, 120.0))
        .with_background_color((3, 7, 13, 255))
        .with_visible(false)
        .with_focusable(false)
        .with_resizable(false)
        .with_decorations(false)
        .build(elwt)?;
    let capture_url = format!("{}/voice-capture.html", state.base_url);
    // Autoplay must be on: WebView2 otherwise blocks the AudioContext of this
    // hidden window (autoplay policy), so the microphone graph never runs.
    let capture_builder = WebViewBuilder::new()
        .with_url(capture_url.as_str())
        .with_autoplay(true)
        .with_permission_handler(|kind: PermissionKind| match kind {
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        });
    let capture_builder = apply_windows_webview_args(capture_builder);
    let capture_webview = build_webview(capture_builder, &capture_window)?;
    state.capture_window = Some(capture_window);
    state.capture_webview = Some(capture_webview);

    /* ── Tray ─────────────────────────────────────────────────────────────── */
    match tray::create(
        TRAY_PNG,
        state.desktop_settings.launch_at_login,
        &state.hotkey_label,
        &state.ptt_mode,
    ) {
        Ok(tray_icon) => state.tray = Some(tray_icon),
        Err(error) => log_line(
            Some(&state.data_dir),
            &format!("{error}; closing the window will quit instead of hiding"),
        ),
    }
    Ok(())
}

/// Extra WebView2 flags for both windows: keep the autoplay policy that lets
/// the hidden capture window run its AudioContext, and stop Windows from
/// throttling timers/audio in hidden or occluded windows.
#[cfg(windows)]
const WINDOWS_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";

#[cfg(windows)]
fn apply_windows_webview_args(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
    use wry::WebViewBuilderExtWindows;
    builder.with_additional_browser_args(WINDOWS_BROWSER_ARGS)
}

#[cfg(not(windows))]
fn apply_windows_webview_args(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
    builder
}

/// Build the platform webview. Linux uses the GTK container of the tao window,
/// which works on both X11 and Wayland; Windows/macOS build on the window handle.
fn build_webview<'a>(builder: WebViewBuilder<'a>, window: &'a Window) -> anyhow::Result<WebView> {
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let container = window
            .default_vbox()
            .ok_or_else(|| anyhow::anyhow!("the window has no GTK container"))?;
        Ok(builder.build_gtk(container)?)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(builder.build(window)?)
    }
}

/* ── Window / tray / IPC actions ──────────────────────────────────────────── */

fn show_main_window(desktop: &mut DesktopState) {
    if desktop.quitting {
        return;
    }
    if let Some(window) = &desktop.main_window {
        if window.is_minimized() {
            window.set_minimized(false);
        }
        window.set_visible(true);
        window.set_focus();
    }
}

fn handle_menu(desktop: &mut DesktopState, id: &str, control_flow: &mut ControlFlow) {
    match id {
        "show" => show_main_window(desktop),
        "login" => {
            let next = !desktop.desktop_settings.launch_at_login;
            let _ = apply_launch_setting(desktop, next);
        }
        "quit" => request_quit(desktop, control_flow),
        _ => {}
    }
}

fn handle_ipc(desktop: &mut DesktopState, request: IpcRequest) {
    let result: Result<Value, String> = match request.method.as_str() {
        "getDesktopSettings" => Ok(json!({
            "launchAtLogin": desktop.desktop_settings.launch_at_login,
            "hotkey": desktop.hotkey_label,
            "pttMode": desktop.ptt_mode,
            "platform": desktop.platform,
            "port": desktop.port,
            "appVersion": APP_VERSION,
        })),
        "setLaunchAtLogin" => {
            let enabled = request
                .params
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (ok, error) = apply_launch_setting(desktop, enabled);
            Ok(json!({
                "ok": ok,
                "launchAtLogin": desktop.desktop_settings.launch_at_login,
                "error": error,
            }))
        }
        "showWindow" => {
            show_main_window(desktop);
            Ok(json!(true))
        }
        "reconnectMicrophone" => {
            let reloaded = desktop
                .capture_webview
                .as_ref()
                .map(|webview| webview.evaluate_script("window.location.reload();").is_ok())
                .unwrap_or(false);
            if reloaded {
                log_line(
                    Some(&desktop.data_dir),
                    "microphone capture window reloaded from the setup check",
                );
                Ok(json!({ "ok": true }))
            } else {
                Err("The microphone capture window is not available. Restart J.A.R.V.I.S. and try again.".to_string())
            }
        }
        "settingsChanged" => {
            let next = request
                .params
                .get("settings")
                .and_then(|settings| settings.get("pttHotkey"))
                .and_then(Value::as_str)
                .map(|value| value.trim().to_string())
                .unwrap_or_default();
            if !next.is_empty() && next != desktop.hotkey_label {
                desktop.hotkey_label = next;
                desktop.hotkey.set_hotkey(&desktop.hotkey_label);
                if desktop.hotkey.is_active() {
                    let voice = desktop.services.voice();
                    let _runtime = desktop.backend.rt.enter();
                    desktop.hotkey.release(&voice);
                }
                refresh_tray(desktop);
                log_line(
                    Some(&desktop.data_dir),
                    &format!("push-to-talk hotkey is now {}", desktop.hotkey_label),
                );
            }
            Ok(json!({ "ok": true }))
        }
        other => Err(format!("Unknown desktop method: {other}")),
    };

    if let Some(webview) = &desktop.main_webview {
        let script = bridge::response_script(request.id, &result);
        let _ = webview.evaluate_script(&script);
    }
}

fn refresh_tray(desktop: &DesktopState) {
    if let Some(tray_icon) = &desktop.tray {
        tray_icon.refresh(
            &desktop.hotkey_label,
            &desktop.ptt_mode,
            desktop.desktop_settings.launch_at_login,
        );
    }
}

/// Update the OS login item, the saved preference and the tray check mark.
/// Returns `(ok, error_message)`.
fn apply_launch_setting(desktop: &mut DesktopState, enabled: bool) -> (bool, Option<String>) {
    match autostart::apply_login_item(enabled, &desktop.exe_path) {
        Ok(()) => {
            desktop.desktop_settings.launch_at_login = enabled;
            if let Err(error) = autostart::write_settings(&desktop.data_dir, &desktop.desktop_settings) {
                log_line(
                    Some(&desktop.data_dir),
                    &format!("could not save desktop settings: {error}"),
                );
            }
            refresh_tray(desktop);
            (true, None)
        }
        Err(error) => {
            log_line(
                Some(&desktop.data_dir),
                &format!("start on login could not be updated: {error}"),
            );
            // Put the tray check mark back to the value that is really active.
            refresh_tray(desktop);
            (false, Some(error))
        }
    }
}

fn request_quit(desktop: &mut DesktopState, control_flow: &mut ControlFlow) {
    shutdown(desktop);
    *control_flow = ControlFlow::Exit;
}

fn shutdown(desktop: &mut DesktopState) {
    if desktop.cleaned {
        return;
    }
    desktop.cleaned = true;
    desktop.quitting = true;
    {
        let voice = desktop.services.voice();
        desktop.hotkey.stop(&voice);
        let _runtime = desktop.backend.rt.enter();
        let _ = voice.set_ptt(false);
    }
    desktop.backend.shutdown();
    desktop.tray.take();
    desktop.main_webview.take();
    desktop.capture_webview.take();
    desktop.main_window.take();
    desktop.capture_window.take();
    log_line(Some(&desktop.data_dir), "J.A.R.V.I.S. desktop stopped");
}
