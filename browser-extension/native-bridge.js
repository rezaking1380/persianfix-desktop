// Optional Rust bridge. The extension remains fully functional without it.
// Host registration is documented in native-host/README.md.
(() => {
  let port;
  globalThis.PFNative = {
    connect() { try { port = chrome.runtime.connectNative('com.persianfix.host'); return !!port; } catch { return false; } },
    request(command, mode, text) { return new Promise(resolve => { if (!port && !this.connect()) return resolve(null); const onMessage = m => { port.onMessage.removeListener(onMessage); resolve(m?.text ?? null); }; port.onMessage.addListener(onMessage); port.postMessage({ command, mode, text }); }); }
  };
})();
