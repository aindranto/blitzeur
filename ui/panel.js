// Quick Panel: cari, pilih dengan panah atau angka, Enter tempel.
(function () {
  var invoke = window.BZ.invoke;
  var qEl = document.getElementById("q");
  var listEl = document.getElementById("list");
  var previewEl = document.getElementById("preview");
  var messageEl = document.getElementById("message");

  var items = [];
  var selected = 0;
  var debounce = null;

  function showMessage(text) {
    if (text) {
      messageEl.textContent = text;
      messageEl.className = "panel-message show";
    } else {
      messageEl.textContent = "";
      messageEl.className = "panel-message";
    }
  }

  function groupLabel(item) {
    if (item.pinned) return "Disematkan";
    return item.folder_name || "Tanpa folder";
  }

  function render() {
    listEl.innerHTML = "";
    if (items.length === 0) {
      var empty = document.createElement("div");
      empty.className = "panel-empty";
      empty.textContent = qEl.value.trim()
        ? "Tidak ada templat yang cocok. Coba kata lain, atau tambah templat lewat tombol Kelola."
        : "Belum ada templat. Tambah lewat tombol Kelola.";
      listEl.appendChild(empty);
      previewEl.textContent = "";
      return;
    }
    if (selected >= items.length) selected = items.length - 1;
    if (selected < 0) selected = 0;

    var lastGroup = null;
    items.forEach(function (item, idx) {
      var group = groupLabel(item);
      if (group !== lastGroup) {
        lastGroup = group;
        var sec = document.createElement("div");
        sec.className = "panel-sec";
        sec.textContent = group;
        listEl.appendChild(sec);
      }
      var row = document.createElement("div");
      row.className = "panel-row" + (idx === selected ? " sel" : "");
      row.setAttribute("data-idx", String(idx));

      var num = document.createElement("span");
      num.className = "num";
      num.textContent = idx < 9 ? String(idx + 1) : "";
      row.appendChild(num);

      var nm = document.createElement("span");
      nm.className = "nm";
      nm.textContent = item.name;
      row.appendChild(nm);

      var meta = document.createElement("span");
      meta.className = "meta";
      meta.textContent = item.use_count > 0 ? item.use_count + "x" : "";
      row.appendChild(meta);

      row.addEventListener("mouseenter", function () {
        selected = idx;
        render();
      });
      row.addEventListener("click", function () {
        selected = idx;
        pasteSelected();
      });
      listEl.appendChild(row);
    });

    previewEl.textContent = items[selected] ? items[selected].body : "";
    var selEl = listEl.querySelector(".panel-row.sel");
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
  }

  function load() {
    var query = qEl.value.trim();
    invoke("list_items", { query: query || null })
      .then(function (rows) {
        items = rows;
        selected = 0;
        render();
      })
      .catch(function (e) {
        showMessage(String(e));
      });
  }

  function refreshOnShow() {
    invoke("take_pending_message")
      .then(function (msg) {
        showMessage(msg || "");
      })
      .catch(function () {});
    qEl.value = "";
    load();
    qEl.focus();
    qEl.select();
  }

  function pasteSelected() {
    var item = items[selected];
    if (!item) return;
    showMessage("");
    invoke("paste_item", { id: item.id }).catch(function (e) {
      showMessage(String(e));
    });
  }

  function copySelected() {
    var item = items[selected];
    if (!item) return;
    invoke("copy_item", { id: item.id }).catch(function (e) {
      showMessage(String(e));
    });
  }

  qEl.addEventListener("input", function () {
    clearTimeout(debounce);
    debounce = setTimeout(load, 80);
  });

  document.addEventListener("keydown", function (ev) {
    if (ev.key === "Escape") {
      ev.preventDefault();
      invoke("hide_panel").catch(function () {});
    } else if (ev.key === "ArrowDown") {
      ev.preventDefault();
      selected = Math.min(selected + 1, items.length - 1);
      render();
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      selected = Math.max(selected - 1, 0);
      render();
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      pasteSelected();
    } else if ((ev.ctrlKey || ev.metaKey) && (ev.key === "c" || ev.key === "C")) {
      // Salin templat terpilih, kecuali pengguna sedang menyalin
      // teks pencarian yang ia tandai sendiri.
      var selText = qEl.value.substring(qEl.selectionStart || 0, qEl.selectionEnd || 0);
      if (!selText) {
        ev.preventDefault();
        copySelected();
      }
    } else if (/^[1-9]$/.test(ev.key) && (ev.altKey || qEl.value.trim() === "")) {
      // Angka cepat: Alt+angka selalu, angka polos saat pencarian kosong.
      var idx = Number(ev.key) - 1;
      if (idx < items.length) {
        ev.preventDefault();
        selected = idx;
        render();
        pasteSelected();
      }
    }
  });

  document.getElementById("manage").addEventListener("click", function () {
    invoke("open_main").catch(function () {});
  });

  window.addEventListener("focus", refreshOnShow);
  document.addEventListener("DOMContentLoaded", refreshOnShow);
  refreshOnShow();
})();
