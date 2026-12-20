// Jembatan IPC ke Rust. withGlobalTauri mati, jadi perintah dikirim
// lewat __TAURI_INTERNALS__ dan hanya perintah terdaftar yang bisa
// dipanggil. Helper tampilan bersama panel dan jendela utama juga di sini.
window.BZ = {
  invoke(cmd, args) {
    return window.__TAURI_INTERNALS__.invoke(cmd, args || {});
  },

  // Waktu relatif singkat dari epoch detik.
  relTime(epochSec) {
    if (!epochSec) return "";
    var diff = Math.floor(Date.now() / 1000) - epochSec;
    if (diff < 60) return "baru saja";
    if (diff < 3600) return Math.floor(diff / 60) + " mnt lalu";
    if (diff < 86400) return Math.floor(diff / 3600) + " jam lalu";
    if (diff < 7 * 86400) return Math.floor(diff / 86400) + " hari lalu";
    return new Date(epochSec * 1000).toLocaleDateString("id-ID", {
      day: "numeric", month: "short", year: "numeric",
    });
  },

  fullTime(epochSec) {
    if (!epochSec) return "";
    return new Date(epochSec * 1000).toLocaleString("id-ID", {
      day: "numeric", month: "short", year: "numeric",
      hour: "2-digit", minute: "2-digit",
    });
  },

  // Label baris riwayat. Entri sensitif tidak pernah menampilkan
  // preview mentahnya di daftar, apa pun isi preview dari Rust.
  historyLabel(h) {
    if (h.sensitive) return "Teks sensitif";
    if (h.preview) return h.preview;
    if (h.kind === "image") {
      return "Gambar" + (h.width && h.height ? " " + h.width + "x" + h.height : "");
    }
    return "(kosong)";
  },

  // "ctrl+alt+u" -> "Ctrl+Alt+U", "super+space" -> "Win+Space".
  formatHotkey(value) {
    if (!value) return "";
    var mods = { ctrl: "Ctrl", alt: "Alt", shift: "Shift", super: "Win" };
    var keys = {
      space: "Space", enter: "Enter", tab: "Tab", escape: "Escape",
      arrowup: "ArrowUp", arrowdown: "ArrowDown",
      arrowleft: "ArrowLeft", arrowright: "ArrowRight",
      home: "Home", end: "End", pageup: "PageUp", pagedown: "PageDown",
      insert: "Insert", delete: "Delete", backspace: "Backspace",
      minus: "-", equal: "=", comma: ",", period: ".", slash: "/",
      backslash: "\\", semicolon: ";", quote: "'",
      bracketleft: "[", bracketright: "]", backquote: "`",
    };
    return String(value).split("+").map(function (part) {
      if (mods[part]) return mods[part];
      if (keys[part]) return keys[part];
      return part.toUpperCase();
    }).join("+");
  },
};
