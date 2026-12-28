/**
 * Local dev server for the JARVIS web app. Runs the real Worker code with a
 * small static file responder, so no extra packages are needed.
 *
 * Usage: node web/dev-server.mjs   (PORT=8790 by default)
 */
import http from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import worker from './worker.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const publicRoot = path.join(here, 'public');
const port = Number(process.env.PORT || 8790);

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
  '.txt': 'text/plain; charset=utf-8',
};

async function serveStatic(request) {
  const url = new URL(request.url);
  let pathname = decodeURIComponent(url.pathname);
  if (pathname === '/') pathname = '/index.html';
  const filePath = path.normalize(path.join(publicRoot, pathname));
  if (!filePath.startsWith(publicRoot)) return new Response('Forbidden', { status: 403 });
  try {
    const info = await stat(filePath);
    if (!info.isFile()) throw new Error('not a file');
    const data = await readFile(filePath);
    return new Response(data, {
      status: 200,
      headers: { 'Content-Type': TYPES[path.extname(filePath).toLowerCase()] || 'application/octet-stream' },
    });
  } catch {
    if ((request.headers.get('accept') || '').includes('text/html')) {
      const html = await readFile(path.join(publicRoot, 'index.html'));
      return new Response(html, { status: 200, headers: { 'Content-Type': TYPES['.html'] } });
    }
    return new Response('Not found', { status: 404, headers: { 'Content-Type': 'text/plain' } });
  }
}

const env = {
  ...process.env,
  ASSETS: { fetch: serveStatic },
};

const server = http.createServer(async (req, res) => {
  try {
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const body = chunks.length ? Buffer.concat(chunks) : undefined;
    const host = String(req.headers.host || `127.0.0.1:${port}`).trim();
    const proto = String(req.headers['x-forwarded-proto'] || 'http').split(',')[0].trim() || 'http';
    // The cloud preview proxy keeps its public name in Origin but forwards an internal Host.
    // Use the Origin as the request base for local and private hosts so the same-origin check works.
    const localHost = /^(?:localhost|127\.|10\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.)/.test(host);
    const origin = String(req.headers.origin || '');
    const base = localHost && /^https?:\/\/[^/\s]+$/.test(origin) ? origin : `${proto}://${host}`;
    const request = new Request(`${base}${req.url}`, {
      method: req.method,
      headers: req.headers,
      body: ['GET', 'HEAD'].includes(req.method) ? undefined : body,
    });
    const response = await worker.fetch(request, env);
    res.writeHead(response.status, Object.fromEntries(response.headers));
    res.end(Buffer.from(await response.arrayBuffer()));
  } catch (error) {
    res.writeHead(500, { 'Content-Type': 'text/plain' });
    res.end(`Server error: ${error?.message || error}`);
  }
});

server.listen(port, '0.0.0.0', () => {
  console.log(`JARVIS web dev server: http://localhost:${port}`);
});
