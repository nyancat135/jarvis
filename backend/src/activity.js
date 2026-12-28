import { addActivity } from './db.js';
import { broadcast } from './events.js';

/** Persist an activity and push it to every connected HUD over WebSocket. */
export function logActivity(input) {
  try {
    const activity = addActivity(input);
    broadcast({ type: 'activity', activity });
    return activity;
  } catch (error) {
    console.error('[activity] failed to record:', error.message);
    return null;
  }
}
