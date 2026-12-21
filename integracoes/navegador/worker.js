// Never send filenames, URLs or totals to the host. 101 = clear, 102 = unknown.
let port, timer, busy = false, pending = false;
let tracked = new Set();
function percent(rows) {
  if (rows.some(row => !(row.totalBytes > 0))) return 102;
  const sum = field => rows.reduce((n, row) => n + row[field], 0);
  return Math.max(0, Math.min(99, Math.floor(100 * sum('bytesReceived') / sum('totalBytes'))));
}
function send(value) {
  if (!port) {
    port = chrome.runtime.connectNative('br.obsidiana.ilha');
    const conn = port;
    conn.onDisconnect.addListener(() => {
      void chrome.runtime.lastError;
      if (port === conn) port = null;
    });
  }
  port.postMessage(value);
}
async function refresh() {
  if (busy) { pending = true; return; }
  busy = true;
  clearTimeout(timer);
  try {
    const rows = await chrome.downloads.search({ state: 'in_progress', paused: false });
    const active = rows.filter(d => !d.incognito && !d.paused && d.state === 'in_progress');
    if (active.length) {
      tracked = new Set(active.map(row => row.id));
      send(percent(active));
    } else if (tracked.size) {
      const end = await Promise.all([...tracked].map(id => chrome.downloads.search({id})));
      send(end.every(([d]) => d && !d.incognito && d.state === 'complete') ? 100 : 101);
      tracked.clear();
      const conn = port;
      port = null;
      // Let the native host acknowledge delivery before closing.
      conn.onMessage.addListener(() => conn.disconnect());
      setTimeout(() => conn.disconnect(), 1000);
    }
  } finally {
    busy = false;
    if (pending) { pending = false; timer = setTimeout(refresh, 50); }
    else if (tracked.size) timer = setTimeout(refresh, 1500);
  }
}
chrome.downloads.onCreated.addListener(refresh);
chrome.downloads.onChanged.addListener(delta => {
  if (delta.state || delta.paused || delta.error) refresh();
});
chrome.downloads.onErased.addListener(refresh);
refresh();
