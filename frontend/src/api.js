async function request(path, options = {}) {
  const headers = { ...(options.body ? { 'Content-Type': 'application/json' } : {}), ...(options.headers || {}) };
  let response;
  try {
    response = await fetch(path, { ...options, headers });
  } catch {
    const error = new Error('The local backend is offline.');
    error.offline = true;
    throw error;
  }
  if (response.status === 204) return null;
  let data = null;
  const raw = await response.text();
  if (raw) {
    try {
      data = JSON.parse(raw);
    } catch {
      data = { error: raw.slice(0, 300) };
    }
  }
  if (!response.ok) {
    const error = new Error(data?.error || `Request failed (${response.status})`);
    error.status = response.status;
    error.code = data?.code;
    error.data = data;
    throw error;
  }
  return data;
}

export const api = {
  bootstrap: () => request('/api/bootstrap'),
  health: () => request('/api/health'),
  updateSettings: (payload) => request('/api/settings', { method: 'PUT', body: JSON.stringify(payload) }),
  chat: (message, source = 'text') =>
    request('/api/chat', { method: 'POST', body: JSON.stringify({ message, source }) }),
  clearHistory: () => request('/api/history', { method: 'DELETE' }),
  confirmAction: (id) => request(`/api/actions/${encodeURIComponent(id)}/confirm`, { method: 'POST' }),
  cancelAction: (id) => request(`/api/actions/${encodeURIComponent(id)}/cancel`, { method: 'POST' }),
  testEmail: (email) => request('/api/email/test', { method: 'POST', body: JSON.stringify({ email }) }),
  gmailStatus: () => request('/api/gmail/status'),
  gmailConnect: () => request('/api/gmail/connect', { method: 'POST', body: '{}' }),
  gmailDisconnect: () => request('/api/gmail/disconnect', { method: 'POST', body: '{}' }),
  scanApps: () => request('/api/apps/scan', { method: 'POST' }),
  apps: () => request('/api/apps'),
  media: () => request('/api/media'),
  mediaControl: (action) => request('/api/media/control', { method: 'POST', body: JSON.stringify({ action }) }),
  setupCheck: (payload = {}) => request('/api/setup/check', { method: 'POST', body: JSON.stringify(payload) }),
  setupFix: (action) => request('/api/setup/fix', { method: 'POST', body: JSON.stringify({ action }) }),
};

export function wsUrl() {
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${protocol}//${window.location.host}/ws`;
}

export function loadMailto(url) {
  if (!url) return;
  try {
    const link = document.createElement('a');
    link.href = url;
    link.rel = 'noopener';
    link.style.display = 'none';
    document.body.appendChild(link);
    link.click();
    setTimeout(() => link.remove(), 300);
  } catch {
    window.location.href = url;
  }
}
