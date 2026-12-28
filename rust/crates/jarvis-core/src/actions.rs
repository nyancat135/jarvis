//! Pending confirmation actions ported from `backend/src/services/actions.js`.

use serde_json::{json, Value};

use crate::activity::log_activity;
use crate::db::{Draft, Message, PendingAction};
use crate::email;
use crate::system::{one_line, run_shell, ShellResult};
use crate::Ctx;

/// Create a pending confirmation action, persist it and notify the HUD.
pub fn create_pending_action(
    ctx: &Ctx,
    action_type: &str,
    payload: Value,
    summary: &str,
    detail: &str,
) -> PendingAction {
    let summary = if summary.trim().is_empty() { "Confirm this action" } else { summary };
    let id = format!("act-{}", crate::util::uuid_v4());
    let action = ctx
        .db
        .create_pending(&id, action_type, &payload, summary, detail)
        .unwrap_or_else(|_| PendingAction {
            id: id.clone(),
            action_type: action_type.to_string(),
            payload: payload.clone(),
            summary: summary.to_string(),
            detail: detail.to_string(),
            status: "pending".to_string(),
            created_at: crate::util::now_iso(),
            resolved_at: None,
        });
    ctx.events
        .broadcast(json!({ "type": "pending", "action": action }));
    action
}

pub fn get_latest_pending(ctx: &Ctx, action_type: Option<&str>) -> Option<PendingAction> {
    ctx.db.latest_pending_action(action_type).ok().flatten()
}

pub fn has_pending(ctx: &Ctx, action_type: Option<&str>) -> bool {
    get_latest_pending(ctx, action_type).is_some()
}

pub fn get_open_pending_actions(ctx: &Ctx) -> Vec<PendingAction> {
    ctx.db.list_pending_actions().unwrap_or_default()
}

fn publish_assistant_message(ctx: &Ctx, content: &str, steps: Value) -> Option<Message> {
    let message = ctx
        .db
        .add_message("assistant", content, json!({ "steps": steps, "provider": "system" }))
        .ok()?;
    ctx.events
        .broadcast(json!({ "type": "message", "message": message }));
    Some(message)
}

fn publish_pending_resolved(ctx: &Ctx, id: &str, status: &str) {
    ctx.events
        .broadcast(json!({ "type": "pending_resolved", "id": id, "status": status }));
}

/// Run a pending action after explicit confirmation from the UI or chat.
pub async fn confirm_action(ctx: &Ctx, id: &str) -> Value {
    let action = ctx.db.get_pending(id).ok().flatten();
    let Some(action) = action.filter(|a| a.status == "pending") else {
        return json!({ "ok": false, "speech": "That request is no longer waiting for confirmation, sir." });
    };

    if action.action_type == "send_email" {
        let draft_id = action
            .payload
            .get("draftId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let draft: Option<Draft> = if draft_id.is_empty() {
            None
        } else {
            ctx.db.get_draft(&draft_id).ok().flatten()
        };
        let Some(draft) = draft else {
            let _ = ctx.db.resolve_pending(id, "cancelled");
            publish_pending_resolved(ctx, id, "cancelled");
            return json!({ "ok": false, "speech": "I couldn't find that draft anymore, sir." });
        };
        let result = email::send_draft(ctx, &draft_id).await;
        let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if !ok {
            // Keep the pending action so the user can retry or cancel.
            return json!({
                "ok": false,
                "speech": result.get("speech").cloned().unwrap_or(Value::Null),
                "error": result.get("error").cloned().unwrap_or(Value::Null)
            });
        }
        let resolved = ctx.db.resolve_pending(id, "confirmed").ok().flatten();
        publish_pending_resolved(ctx, id, "confirmed");
        let label = if draft.recipient_name.is_empty() { draft.to.clone() } else { draft.recipient_name.clone() };
        let speech = result.get("speech").and_then(|v| v.as_str()).unwrap_or("Sent, sir.").to_string();
        let message = publish_assistant_message(
            ctx,
            &speech,
            json!([{ "tool": "send_email", "ok": true, "summary": format!("Sent to {label}") }]),
        );
        return json!({
            "ok": true,
            "speech": speech,
            "mailtoUrl": result.get("mailtoUrl").cloned().filter(|v| !v.is_null()).unwrap_or(Value::Null),
            "mode": result.get("mode").cloned().unwrap_or(Value::Null),
            "action": resolved,
            "message": message
        });
    }

    if action.action_type == "run_shell" {
        let command = action.payload.get("command").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let shell_hint = action.payload.get("shell").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let result: ShellResult = run_shell(&command, &shell_hint).await;
        let resolved = ctx.db.resolve_pending(id, "confirmed").ok().flatten();
        publish_pending_resolved(ctx, id, "confirmed");
        log_activity(
            ctx,
            "shell",
            if result.ok { "Shell command run" } else { "Shell command failed" },
            &one_line(&command, 110),
            if result.ok { "ok" } else { "error" },
        );
        let speech = if result.ok {
            if result.speech.is_empty() { "Done, sir.".to_string() } else { result.speech.clone() }
        } else if result.speech.is_empty() {
            "The command failed, sir.".to_string()
        } else {
            result.speech.clone()
        };
        let message = publish_assistant_message(
            ctx,
            &speech,
            json!([{
                "tool": "run_shell",
                "ok": result.ok,
                "summary": if result.ok { "Confirmed and executed" } else { "Confirmed, failed" }
            }]),
        );
        return json!({
            "ok": result.ok,
            "speech": speech,
            "action": resolved,
            "message": message,
            "result": {
                "stdout": result.stdout,
                "stderr": result.stderr,
                "exitCode": result.exit_code,
                "timedOut": result.timed_out
            }
        });
    }

    let _ = ctx.db.resolve_pending(id, "confirmed");
    publish_pending_resolved(ctx, id, "confirmed");
    json!({ "ok": true, "speech": "Done, sir." })
}

/// Cancel a pending action, discard drafts and notify the HUD.
pub async fn cancel_action(ctx: &Ctx, id: &str) -> Value {
    let action = ctx.db.get_pending(id).ok().flatten();
    let Some(action) = action.filter(|a| a.status == "pending") else {
        return json!({ "ok": false, "speech": "There is nothing waiting for confirmation, sir." });
    };
    let resolved = ctx.db.resolve_pending(id, "cancelled").ok().flatten();
    publish_pending_resolved(ctx, id, "cancelled");
    if action.action_type == "send_email" {
        if let Some(draft_id) = action.payload.get("draftId").and_then(|v| v.as_str()) {
            if !draft_id.is_empty() {
                let _ = ctx.db.set_draft_status(draft_id, "cancelled");
                log_activity(ctx, "email", "Draft discarded", &action.summary, "info");
            }
        }
    } else if action.action_type == "run_shell" {
        log_activity(ctx, "safety", "Command cancelled", &action.summary, "info");
    }
    let message = publish_assistant_message(
        ctx,
        "Cancelled, sir.",
        json!([{ "tool": "cancel_action", "ok": true, "summary": "Cancelled" }]),
    );
    json!({
        "ok": true,
        "speech": "Cancelled, sir.",
        "action": resolved,
        "message": message
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx(tag: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!("jarvis-actions-test-{tag}-{}", uuid::Uuid::new_v4()));
        let config = crate::Config {
            data_dir: dir.clone(),
            screenshots_dir: dir.join("screenshots"),
            models_dir: dir.join("models"),
            db_path: dir.join("jarvis.sqlite"),
            port: 8787,
            host: "127.0.0.1".into(),
            extra_origins: vec![],
            is_windows: cfg!(windows),
            is_mac: cfg!(target_os = "macos"),
            is_linux: cfg!(target_os = "linux"),
        };
        Ctx::new(config).expect("ctx")
    }

    #[test]
    fn pending_action_create_and_list() {
        let ctx = test_ctx("create");
        let action = create_pending_action(
            &ctx,
            "run_shell",
            json!({"command": "echo hi", "shell": "bash"}),
            "Run shell command: echo hi",
            "echo hi",
        );
        assert!(action.id.starts_with("act-"));
        assert_eq!(action.status, "pending");
        assert_eq!(get_open_pending_actions(&ctx).len(), 1);
        assert!(has_pending(&ctx, Some("run_shell")));
        assert!(has_pending(&ctx, None));
        assert!(!has_pending(&ctx, Some("send_email")));
        assert_eq!(get_latest_pending(&ctx, None).unwrap().id, action.id);
    }

    #[tokio::test]
    async fn cancel_action_cancels_draft_and_publishes_message() {
        let ctx = test_ctx("cancel");
        let draft = ctx
            .db
            .create_draft("draft-1", "bob@example.com", "Hi", "Body", "", "", "Bob")
            .unwrap();
        let action = create_pending_action(
            &ctx,
            "send_email",
            json!({ "draftId": draft.id }),
            "Send email to Bob",
            "Hi",
        );
        let result = cancel_action(&ctx, &action.id).await;
        assert_eq!(result["ok"], true);
        assert_eq!(result["speech"], "Cancelled, sir.");
        assert_eq!(result["action"]["status"], "cancelled");
        assert_eq!(result["message"]["role"], "assistant");
        assert_eq!(result["message"]["content"], "Cancelled, sir.");
        assert_eq!(ctx.db.get_draft("draft-1").unwrap().unwrap().status, "cancelled");
        assert!(get_open_pending_actions(&ctx).is_empty());
        let activities = ctx.db.list_activities(10).unwrap();
        assert!(activities.iter().any(|a| a.title == "Draft discarded"));

        // Cancelling again reports that nothing is waiting.
        let again = cancel_action(&ctx, &action.id).await;
        assert_eq!(again["ok"], false);
        assert_eq!(again["speech"], "There is nothing waiting for confirmation, sir.");
    }

    #[tokio::test]
    async fn confirm_unknown_action_is_rejected() {
        let ctx = test_ctx("confirm-unknown");
        let result = confirm_action(&ctx, "act-does-not-exist").await;
        assert_eq!(result["ok"], false);
        assert_eq!(result["speech"], "That request is no longer waiting for confirmation, sir.");
    }

    #[tokio::test]
    async fn confirm_run_shell_executes_command() {
        if cfg!(windows) {
            return; // The test command uses a POSIX shell.
        }
        let ctx = test_ctx("confirm-shell");
        let action = create_pending_action(
            &ctx,
            "run_shell",
            json!({"command": "echo confirmed-ok", "shell": "bash"}),
            "Run echo",
            "echo confirmed-ok",
        );
        let result = confirm_action(&ctx, &action.id).await;
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["action"]["status"], "confirmed");
        assert!(result["speech"].as_str().unwrap().contains("Done, sir. confirmed-ok"));
        assert_eq!(result["result"]["stdout"], "confirmed-ok");
        assert_eq!(result["result"]["exitCode"], 0);
        assert_eq!(result["message"]["content"], result["speech"]);
        assert!(get_open_pending_actions(&ctx).is_empty());
        let activities = ctx.db.list_activities(10).unwrap();
        assert!(activities.iter().any(|a| a.title == "Shell command run"));
    }
}
