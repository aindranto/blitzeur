// Jembatan IPC ke Rust. withGlobalTauri mati, jadi perintah dikirim
// lewat __TAURI_INTERNALS__ dan hanya perintah terdaftar yang bisa
// dipanggil. Helper tampilan bersama panel dan jendela utama juga di sini.
// Tema antarmuka: "dark" bawaan, "light", atau "system" mengikuti
// prefers-color-scheme Windows dan bereaksi saat berubah.
var bzThemeSetting = "dark";
var bzThemeMedia = window.matchMedia
  ? window.matchMedia("(prefers-color-scheme: light)")
  : null;
function bzApplyTheme() {
  var resolved = bzThemeSetting === "system"
    ? (bzThemeMedia && bzThemeMedia.matches ? "light" : "dark")
    : bzThemeSetting;
  document.documentElement.setAttribute("data-theme", resolved);
  document.documentElement.style.colorScheme = resolved;
  return resolved;
}
if (bzThemeMedia && bzThemeMedia.addEventListener) {
  bzThemeMedia.addEventListener("change", function () {
    if (bzThemeSetting === "system") bzApplyTheme();
  });
}
bzApplyTheme();

// Lomba hidup aplikasi: jendela bisa meminta data sebelum Rust
// selesai mendaftarkan state-nya, dan Tauri menolak dengan pesan
// state not managed. Itu keadaan sesaat yang beres sendiri, jadi
// permintaan awal dicoba lagi diam-diam beberapa kali. Error lain
// langsung diteruskan tanpa coba lagi.
function bzIsStateNotReady(error) {
  return String(error).indexOf("state not managed") >= 0;
}
function bzRetryInvoke(invokeFn, cmd, args, delays) {
  var waits = delays || [100, 200, 400, 800, 1600];
  function attempt(index) {
    return invokeFn(cmd, args).catch(function (error) {
      if (!bzIsStateNotReady(error) || index >= waits.length) throw error;
      return new Promise(function (resolve) {
        setTimeout(resolve, waits[index]);
      }).then(function () { return attempt(index + 1); });
    });
  }
  return attempt(0);
}

window.BZ = {
  t: window.BZI18N.t,
  setTheme(value) {
    bzThemeSetting = value === "light" || value === "system" ? value : "dark";
    bzApplyTheme();
    return bzThemeSetting;
  },
  theme() { return bzThemeSetting; },
  setLanguage: window.BZI18N.setLanguage,
  language: window.BZI18N.language,
  invoke(cmd, args) {
    return window.__TAURI_INTERNALS__.invoke(cmd, args || {});
  },
  // Untuk pemuatan awal yang bisa kena lomba state belum siap.
  invokeRetry(cmd, args) {
    return bzRetryInvoke(window.BZ.invoke, cmd, args || {});
  },

  // Galat mentah dari Rust/SQLite/jaringan dipetakan ke pesan
  // manusia yang bisa ditindak, dalam bahasa antarmuka.
  friendlyError(error) {
    var raw = String(error || "");
    var low = raw.toLowerCase();
    if (low.indexOf("clipboard") >= 0 && (low.indexOf("dipakai") >= 0 || low.indexOf("in use") >= 0)) {
      return window.BZ.t("errorClipboard");
    }
    if (low.indexOf("tidak ditemukan") >= 0 || low.indexOf("not found") >= 0) {
      return window.BZ.t("errorNotFound");
    }
    if (low.indexOf("sqlite") >= 0 || low.indexOf("database") >= 0 || low.indexOf("no such table") >= 0 || low.indexOf("readonly") >= 0) {
      return window.BZ.t("errorDatabase");
    }
    if (low.indexOf("network") >= 0 || low.indexOf("dns") >= 0 || low.indexOf("timed out") >= 0 || low.indexOf("connection") >= 0) {
      return window.BZ.t("errorNetwork");
    }
    // Pesan Rust yang sudah manusiawi (mengandung spasi dan
    // diakhiri titik) diteruskan apa adanya.
    if (raw.length > 12 && raw.indexOf(" ") >= 0 && /[.!?]$/.test(raw.trim())) return raw;
    return window.BZ.t("errorGeneric");
  },

  editorSnapshot(name, folderId, body, pinned) {
    return JSON.stringify([name || "", folderId || "", body || "", !!pinned]);
  },
  isEditorDirty(snapshot, name, folderId, body, pinned) {
    return snapshot !== window.BZ.editorSnapshot(name, folderId, body, pinned);
  },
  validateTemplate(name, body) {
    if (!String(name || "").trim()) return "nameRequired";
    if (String(name).trim().length > 120) return "nameTooLong";
    if (!String(body || "").trim()) return "bodyRequired";
    return null;
  },

  // Waktu relatif singkat dari epoch detik.
  relTime(epochSec) {
    if (!epochSec) return "";
    var diff = Math.floor(Date.now() / 1000) - epochSec;
    if (diff < 60) return window.BZ.t("justNow");
    if (diff < 3600) return window.BZ.t("minutesAgo", { count: Math.floor(diff / 60) });
    if (diff < 86400) return window.BZ.t("hoursAgo", { count: Math.floor(diff / 3600) });
    if (diff < 7 * 86400) return window.BZ.t("daysAgo", { count: Math.floor(diff / 86400) });
    return new Date(epochSec * 1000).toLocaleDateString(window.BZ.language() === "en" ? "en-GB" : "id-ID", {
      day: "numeric", month: "short", year: "numeric",
    });
  },

  fullTime(epochSec) {
    if (!epochSec) return "";
    return new Date(epochSec * 1000).toLocaleString(window.BZ.language() === "en" ? "en-GB" : "id-ID", {
      day: "numeric", month: "short", year: "numeric",
      hour: "2-digit", minute: "2-digit",
    });
  },

  // Label baris riwayat: isi apa adanya.
  historyLabel(h) {
    if (h.preview) return h.preview;
    if (h.kind === "image") {
      return window.BZ.t("image") + (h.width && h.height ? " " + h.width + "x" + h.height : "");
    }
    return window.BZ.t("empty");
  },

  // ---------- tree folder (panel dan jendela utama) ----------

  // Susun cabang tree dari folder, templat, dan riwayat.
  // Urutan mengikuti data: cabang Disematkan dulu (templat
  // disematkan pindah ke sini, tidak dobel di foldernya), lalu
  // folder sesuai urutan list_folders, lalu Tanpa folder, lalu
  // Riwayat clipboard. histories null berarti tanpa cabang
  // riwayat (jendela utama); array kosong tetap membuat cabang.
  buildTree(folders, items, histories) {
    folders = folders || [];
    items = items || [];
    var branches = [];
    var knownFolder = {};
    folders.forEach(function (f) { knownFolder[f.id] = true; });

    function itemEntry(item, branchKey) {
      return { type: "item", item: item, branchKey: branchKey };
    }

    var pinned = items.filter(function (i) { return i.pinned; });
    if (pinned.length) {
      branches.push({
        key: "pinned", kind: "pinned", label: window.BZ.t("pinned"), folderId: null,
        children: pinned.map(function (i) { return itemEntry(i, "pinned"); }),
      });
    }
    folders.forEach(function (folder) {
      var key = "folder:" + folder.id;
      branches.push({
        key: key, kind: "folder", label: folder.name, folderId: folder.id,
        children: items
          .filter(function (i) { return !i.pinned && i.folder_id === folder.id; })
          .map(function (i) { return itemEntry(i, key); }),
      });
    });
    var noFolder = items.filter(function (i) {
      return !i.pinned && (!i.folder_id || !knownFolder[i.folder_id]);
    });
    if (noFolder.length) {
      branches.push({
        key: "none", kind: "none", label: window.BZ.t("noFolder"), folderId: null,
        children: noFolder.map(function (i) { return itemEntry(i, "none"); }),
      });
    }
    if (histories) {
      branches.push({
        key: "history", kind: "history", label: window.BZ.t("historyBranch"), folderId: null,
        children: histories.map(function (hist) {
          return { type: "history", hist: hist, branchKey: "history" };
        }),
      });
    }
    return branches;
  },

  // Baris yang terlihat: baris cabang selalu tampil, anaknya hanya
  // bila cabang terbuka. closed adalah peta key -> true.
  visibleRows(branches, closed) {
    closed = closed || {};
    var rows = [];
    (branches || []).forEach(function (branch) {
      var open = !closed[branch.key];
      rows.push({ type: "branch", branch: branch, branchKey: branch.key, open: open });
      if (open) {
        branch.children.forEach(function (child) { rows.push(child); });
      }
    });
    return rows;
  },

  // Identitas stabil satu baris, untuk menjaga pilihan saat tree
  // dibuka-tutup atau daftar dimuat ulang.
  rowKey(row) {
    if (!row) return "";
    if (row.type === "branch") return "branch:" + row.branch.key;
    if (row.type === "item") return "item:" + row.item.id;
    return "history:" + row.hist.id;
  },

  // Ikon garis kecil (SVG, bukan emoji): folder, dokumen, riwayat,
  // panah cabang. Isinya tetap dari kode sendiri, aman innerHTML.
  icon(name) {
    var paths = {
      folder: '<path d="M2.5 4.5a1 1 0 0 1 1-1h3l1.5 2h4.5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1z"/>',
      doc: '<path d="M4 2.5h5L12 5.5v8a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-10a1 1 0 0 1 1-1z"/><path d="M9 2.5v3h3"/>',
      history: '<path d="M3.5 8a4.5 4.5 0 1 1 1.3 3.2"/><path d="M3.5 12.5v-3h3"/><path d="M8 5.5V8l2 1.2"/>',
      chevron: '<path d="M6 3.5 10.5 8 6 12.5"/>',
    };
    var span = document.createElement("span");
    span.className = "tree-icon tree-icon-" + name;
    span.setAttribute("aria-hidden", "true");
    span.innerHTML =
      '<svg viewBox="0 0 16 16" width="14" height="14" fill="none" ' +
      'stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" ' +
      'stroke-linecap="round">' + (paths[name] || paths.doc) + "</svg>";
    return span;
  },

  // "ctrl+alt+u" -> "Ctrl+Alt+U", "super+space" -> "Win+Space".
  formatHotkey(value) {
    if (!value) return "";
    var mods = { ctrl: "Ctrl", alt: "Alt", shift: "Shift", super: "Win" };
    var keys = {
      space: window.BZ.language() === "en" ? "Space" : "Spasi", enter: "Enter", tab: "Tab", escape: "Escape",
      arrowup: window.BZ.language() === "en" ? "Arrow Up" : "Panah Atas",
      arrowdown: window.BZ.language() === "en" ? "Arrow Down" : "Panah Bawah",
      arrowleft: window.BZ.language() === "en" ? "Arrow Left" : "Panah Kiri",
      arrowright: window.BZ.language() === "en" ? "Arrow Right" : "Panah Kanan",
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
