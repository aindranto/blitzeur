// Jembatan IPC ke Rust. withGlobalTauri mati, jadi perintah dikirim
// lewat __TAURI_INTERNALS__ dan hanya perintah terdaftar yang bisa
// dipanggil.
window.BZ = {
  invoke(cmd, args) {
    return window.__TAURI_INTERNALS__.invoke(cmd, args || {});
  },
};
