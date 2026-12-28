//! `window.jarvisDesktop` bridge between the HUD and the Rust desktop shell.
//!
//! The initialization script defines a small promise helper plus the same
//! object shape the Electron preload exposes. Calls travel to Rust over
//! `window.ipc.postMessage(JSON.stringify({ id, method, params }))`; Rust
//! answers with `window.__jarvisResolve(id, ok, payload)` evaluated in the page.

use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct IpcRequest {
    pub id: u64,
    pub method: String,
    pub params: Value,
}

/// Parse one IPC message posted by the HUD. Malformed messages are ignored.
pub fn parse_ipc(body: &str) -> Option<IpcRequest> {
    let value: Value = serde_json::from_str(body).ok()?;
    let id = value.get("id")?.as_u64()?;
    let method = value.get("method")?.as_str()?.trim().to_string();
    if method.is_empty() {
        return None;
    }
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    Some(IpcRequest { id, method, params })
}

const INIT_SCRIPT: &str = r#"(function () {
  if (window.jarvisDesktop) return;
  var pending = new Map();
  var seq = 0;
  window.__jarvisResolve = function (id, ok, payload) {
    var entry = pending.get(id);
    if (!entry) return;
    pending.delete(id);
    if (ok) entry.resolve(payload);
    else entry.reject(new Error((payload && payload.error) || 'Desktop bridge error'));
  };
  function call(method, params) {
    return new Promise(function (resolve, reject) {
      var id = ++seq;
      pending.set(id, { resolve: resolve, reject: reject });
      try {
        window.ipc.postMessage(JSON.stringify({ id: id, method: method, params: params || {} }));
      } catch (error) {
        pending.delete(id);
        reject(error);
      }
    });
  }
  window.jarvisDesktop = {
    isDesktop: true,
    platform: '__PLATFORM__',
    getDesktopSettings: function () { return call('getDesktopSettings'); },
    setLaunchAtLogin: function (enabled) { return call('setLaunchAtLogin', { enabled: !!enabled }); },
    showWindow: function () { return call('showWindow'); },
    reconnectMicrophone: function () { return call('reconnectMicrophone'); },
    settingsChanged: function (settings) {
      var hotkey = (settings && settings.pttHotkey) || '';
      call('settingsChanged', { settings: { pttHotkey: hotkey } }).catch(function () {});
    }
  };
})();"#;

/// JavaScript injected into the main webview before the HUD scripts run.
pub fn initialization_script(platform: &str) -> String {
    INIT_SCRIPT.replace("__PLATFORM__", platform)
}

/// JavaScript that settles the pending promise for `id` in the HUD.
pub fn response_script(id: u64, result: &Result<Value, String>) -> String {
    match result {
        Ok(value) => format!("window.__jarvisResolve && window.__jarvisResolve({id}, true, {value});"),
        Err(message) => {
            let payload = json!({ "error": message });
            format!("window.__jarvisResolve && window.__jarvisResolve({id}, false, {payload});")
        }
    }
}

/// Platform string in the same format as Electron's `process.platform`.
pub fn platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hud_requests() {
        let request = parse_ipc(r#"{"id":7,"method":"setLaunchAtLogin","params":{"enabled":true}}"#)
            .expect("valid request");
        assert_eq!(request.id, 7);
        assert_eq!(request.method, "setLaunchAtLogin");
        assert_eq!(request.params["enabled"], json!(true));
        assert!(parse_ipc("not json").is_none());
        assert!(parse_ipc(r#"{"id":"x","method":"showWindow"}"#).is_none());
        assert!(parse_ipc(r#"{"id":1,"method":"  "}"#).is_none());
    }

    #[test]
    fn init_script_contains_expected_bridge_methods() {
        let script = initialization_script("linux");
        assert!(script.contains("window.jarvisDesktop = {"));
        assert!(script.contains("platform: 'linux'"));
        for method in ["getDesktopSettings", "setLaunchAtLogin", "showWindow", "reconnectMicrophone", "settingsChanged", "__jarvisResolve"] {
            assert!(script.contains(method), "missing {method}");
        }
    }

    #[test]
    fn response_script_settles_promises() {
        let ok = response_script(3, &Ok(json!({"ok": true})));
        assert!(ok.contains("__jarvisResolve(3, true, {\"ok\":true})"));
        let err = response_script(4, &Err("boom".to_string()));
        assert!(err.contains("__jarvisResolve(4, false,"));
        assert!(err.contains("boom"));
    }
}
