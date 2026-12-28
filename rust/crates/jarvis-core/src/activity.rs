use serde_json::Value;

use crate::db::Activity;
use crate::Ctx;

/// Persist an activity row and push it to every connected HUD over WebSocket.
pub fn log_activity(ctx: &Ctx, activity_type: &str, title: &str, detail: &str, status: &str) -> Option<Activity> {
    log_activity_meta(ctx, activity_type, title, detail, status, Value::Object(Default::default()))
}

pub fn log_activity_meta(
    ctx: &Ctx,
    activity_type: &str,
    title: &str,
    detail: &str,
    status: &str,
    meta: Value,
) -> Option<Activity> {
    match ctx.db.add_activity(activity_type, title, detail, status, meta) {
        Ok(activity) => {
            ctx.events.broadcast(serde_json::json!({ "type": "activity", "activity": activity }));
            Some(activity)
        }
        Err(error) => {
            eprintln!("[activity] failed to record: {error:#}");
            None
        }
    }
}
