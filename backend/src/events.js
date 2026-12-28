import { WebSocketServer } from 'ws';
import { EXTRA_ORIGINS } from './config.js';

const clients = new Set();
let wss = null;

function originAllowed(origin, req) {
  if (!origin) return true;
  try {
    const url = new URL(origin);
    if (['localhost', '127.0.0.1', '::1', '[::1]'].includes(url.hostname)) return true;
    const host = req.headers.host;
    const forwardedHost = req.headers['x-forwarded-host'];
    if (host && url.host === host) return true;
    if (forwardedHost && url.host === String(forwardedHost).split(',')[0].trim()) return true;
    if (req.headers['sec-fetch-site'] === 'same-origin') return true;
    if (/\.(freebuff\.site|agent37\.app|style\.dev)$/i.test(url.hostname)) return true;
    return EXTRA_ORIGINS.includes(origin);
  } catch {
    return false;
  }
}

export function broadcast(event) {
  const payload = JSON.stringify(event);
  for (const client of clients) {
    if (client.readyState === 1) {
      try {
        client.send(payload);
      } catch {
        // Ignore a dead socket; close handler removes it.
      }
    }
  }
}

export function attachWebSocket(server) {
  wss = new WebSocketServer({ noServer: true });
  server.on('upgrade', (req, socket, head) => {
    let pathname = '';
    try {
      pathname = new URL(req.url, 'http://localhost').pathname;
    } catch {
      socket.destroy();
      return;
    }
    if (pathname !== '/ws') return;
    if (!originAllowed(req.headers.origin, req)) {
      socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
      socket.destroy();
      return;
    }
    wss.handleUpgrade(req, socket, head, (ws) => {
      wss.emit('connection', ws, req);
    });
  });

  wss.on('connection', (ws) => {
    clients.add(ws);
    ws.send(JSON.stringify({ type: 'hello', at: new Date().toISOString() }));
    ws.on('message', (raw) => {
      try {
        const msg = JSON.parse(String(raw));
        if (msg.type === 'ping') ws.send(JSON.stringify({ type: 'pong', at: new Date().toISOString() }));
      } catch {
        // Ignore malformed frames.
      }
    });
    ws.on('close', () => clients.delete(ws));
    ws.on('error', () => clients.delete(ws));
  });
}

export function clientCount() {
  return clients.size;
}

export function closeWebSockets() {
  for (const client of clients) {
    try {
      client.terminate();
    } catch {
      // Ignore.
    }
  }
  clients.clear();
  if (wss) wss.close();
}
