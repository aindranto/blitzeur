// Quick Panel: cari templat dan riwayat clipboard, pilih dengan
// panah atau angka, Enter tempel. Pratinjau lengkap di kolom kanan.
(function () {
  var invoke = window.BZ.invoke;
  var qEl = document.getElementById("q");
  var listEl = document.getElementById("list");
  var leftEl = document.getElementById("panel-left");
  var dividerEl = document.getElementById("divider");
  var previewEl = document.getElementById("preview");
  var previewNameEl = document.getElementById("preview-name");
  var previewMetaEl = document.getElementById("preview-meta");
  var messageEl = document.getElementById("message");
  var pauseBtn = document.getElementById("pause");
  var promptEl = document.getElementById("macro-prompt");
  var promptTitleEl = document.getElementById("macro-prompt-title");
  var promptBodyEl = document.getElementById("macro-prompt-body");
  var promptHintEl = document.getElementById("macro-prompt-hint");
  var promptCancelBtn = document.getElementById("macro-cancel");
  var promptConfirmBtn = document.getElementById("macro-confirm");

  // Alur makro: {itemId, mode:"paste"|"copy", choices:[], step}
  var macroFlow = null;
  var promptSelected = 0;

  var settings = null;
  var items = [];
  var histories = [];
  // Daftar gabungan: {type:"item", item} lalu {type:"history", hist}.
  var entries = [];
  var selected = 0;
  var debounce = null;
  var loadSeq = 0;

  // Pratinjau riwayat diambil async; token memastikan respons lama
  // tidak menimpa pilihan yang lebih baru.
  var previewKey = null;
  var previewToken = 0;
  var previewCache = {};
  var revealed = false;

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

  function historyEnabled() {
    return !!(settings && settings.history_enabled);
  }

  function updatePauseBtn() {
    if (!historyEnabled()) {
      pauseBtn.textContent = "Riwayat mati";
      pauseBtn.disabled = true;
      pauseBtn.className = "";
      pauseBtn.title = "Pencatatan riwayat dimatikan. Nyalakan lewat Kelola, halaman Pengaturan.";
      return;
    }
    pauseBtn.disabled = false;
    if (settings.history_paused) {
      pauseBtn.textContent = "Lanjutkan pencatatan";
      pauseBtn.className = "paused";
      pauseBtn.title = "Pencatatan sedang dijeda. Klik untuk melanjutkan.";
    } else {
      pauseBtn.textContent = "Jeda pencatatan";
      pauseBtn.className = "";
      pauseBtn.title = "Jeda pencatatan riwayat clipboard.";
    }
  }

  function applySettings(s) {
    settings = s;
    if (s && s.panel_list_width) {
      leftEl.style.width = Math.round(s.panel_list_width) + "px";
    }
    updatePauseBtn();
  }

  function selectEntry(idx) {
    if (idx !== selected) revealed = false;
    selected = idx;
  }

  function render() {
    listEl.innerHTML = "";
    if (entries.length === 0) {
      var empty = document.createElement("div");
      empty.className = "panel-empty";
      if (qEl.value.trim()) {
        empty.textContent = "Tidak ada templat atau riwayat yang cocok. Coba kata lain.";
      } else if (historyEnabled()) {
        empty.textContent = "Belum ada templat dan riwayat masih kosong. Tambah templat lewat Kelola, atau salin teks atau gambar untuk mengisi riwayat.";
      } else {
        empty.textContent = "Belum ada templat. Tambah lewat tombol Kelola.";
      }
      listEl.appendChild(empty);
      previewKey = null;
      previewToken++; // batalkan pratinjau yang masih dalam perjalanan
      previewNameEl.textContent = "";
      previewMetaEl.textContent = "";
      previewEl.innerHTML = "";
      return;
    }
    if (selected >= entries.length) selected = entries.length - 1;
    if (selected < 0) selected = 0;

    var lastGroup = null;
    entries.forEach(function (entry, idx) {
      var group = entry.type === "item" ? groupLabel(entry.item) : "Riwayat clipboard";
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
      var meta = document.createElement("span");
      meta.className = "meta";
      if (entry.type === "item") {
        nm.textContent = entry.item.name;
        meta.textContent = entry.item.use_count > 0 ? entry.item.use_count + "x" : "";
      } else {
        nm.textContent = window.BZ.historyLabel(entry.hist);
        if (entry.hist.pinned) {
          var pin = document.createElement("span");
          pin.className = "pin-tag";
          pin.textContent = "disematkan";
          row.appendChild(nm);
          row.appendChild(pin);
          nm = null;
        }
        meta.textContent = window.BZ.relTime(entry.hist.created_at);
      }
      if (nm) row.appendChild(nm);
      row.appendChild(meta);

      row.addEventListener("mouseenter", function () {
        selectEntry(idx);
        render();
      });
      row.addEventListener("click", function () {
        selectEntry(idx);
        pasteSelected();
      });
      listEl.appendChild(row);
    });

    // Riwayat menyala tapi masih kosong: beri tahu, jangan diam saja.
    // Saat mencari dan tidak ada yang cocok, bagian ini disembunyikan.
    if (historyEnabled() && histories.length === 0 && !qEl.value.trim()) {
      var sec2 = document.createElement("div");
      sec2.className = "panel-sec";
      sec2.textContent = "Riwayat clipboard";
      listEl.appendChild(sec2);
      var note = document.createElement("div");
      note.className = "panel-empty small";
      note.textContent = settings.history_paused
        ? "Pencatatan sedang dijeda, jadi belum ada riwayat baru."
        : "Belum ada riwayat. Teks dan gambar yang disalin akan muncul di sini.";
      listEl.appendChild(note);
    }

    var selEl = listEl.querySelector(".panel-row.sel");
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
    renderPreview();
  }

  function setPreviewHead(name, meta) {
    previewNameEl.textContent = name || "";
    previewMetaEl.textContent = meta || "";
  }

  function renderPreview() {
    var entry = entries[selected];
    if (!entry) return;
    var key = entry.type + ":" +
      (entry.type === "item" ? entry.item.id : entry.hist.id) +
      (revealed ? ":r" : "");
    if (key === previewKey) return;
    previewKey = key;
    var token = ++previewToken;

    if (entry.type === "item") {
      var item = entry.item;
      var parts = [item.folder_name || "Tanpa folder"];
      parts.push(item.use_count > 0 ? "dipakai " + item.use_count + "x" : "belum dipakai");
      if (item.pinned) parts.push("disematkan");
      setPreviewHead(item.name, parts.join(" · "));
      previewEl.innerHTML = "";
      var loadingItem = document.createElement("div");
      loadingItem.className = "preview-note";
      loadingItem.textContent = "Mengolah makro...";
      previewEl.appendChild(loadingItem);
      // Pratinjau menampilkan hasil olahan makro, bukan rumusnya.
      setTimeout(function () {
        if (token !== previewToken) return;
        invoke("preview_macro", { body: item.body })
          .then(function (data) {
            if (token !== previewToken) return;
            previewEl.innerHTML = "";
            var body = document.createElement("div");
            body.className = "preview-text";
            body.textContent = data.text;
            previewEl.appendChild(body);
            if (data.unknown && data.unknown.length) {
              var warn = document.createElement("div");
              warn.className = "preview-warn";
              warn.textContent = "Makro tidak dikenal, ditempel apa adanya: " +
                data.unknown.join(", ");
              previewEl.appendChild(warn);
            }
            if (data.has_list) {
              var note = document.createElement("div");
              note.className = "preview-note";
              note.textContent = "Enter menampilkan pilihan untuk dipilih.";
              previewEl.appendChild(note);
            }
            if (data.open_targets && data.open_targets.length) {
              var note2 = document.createElement("div");
              note2.className = "preview-note";
              note2.textContent = "Enter meminta konfirmasi sebelum membuka target.";
              previewEl.appendChild(note2);
            }
            previewEl.scrollTop = 0;
          })
          .catch(function () {
            if (token !== previewToken) return;
            previewEl.innerHTML = "";
            var raw = document.createElement("div");
            raw.className = "preview-text";
            raw.textContent = item.body;
            previewEl.appendChild(raw);
          });
      }, 30);
      return;
    }

    var hist = entry.hist;
    var hparts = [];
    if (hist.source_app) hparts.push(hist.source_app);
    hparts.push(window.BZ.relTime(hist.created_at));
    if (hist.kind === "image" && hist.width && hist.height) {
      hparts.push(hist.width + "x" + hist.height);
    }
    if (hist.pinned) hparts.push("disematkan");
    setPreviewHead(window.BZ.historyLabel(hist), hparts.join(" · "));

    if (previewCache[key]) {
      renderHistoryPreview(previewCache[key]);
      return;
    }
    previewEl.innerHTML = "";
    var loading = document.createElement("div");
    loading.className = "preview-note";
    loading.textContent = "Memuat pratinjau...";
    previewEl.appendChild(loading);

    // Jeda singkat: menyapu daftar dengan mouse tidak membanjiri IPC,
    // apalagi pratinjau gambar yang data URL-nya besar.
    setTimeout(function () {
      if (token !== previewToken) return;
      invoke("get_history_preview", { id: hist.id, reveal: revealed })
      .then(function (data) {
        previewCache[key] = data;
        if (token !== previewToken) return;
        renderHistoryPreview(data);
      })
      .catch(function (e) {
        if (token !== previewToken) return;
        previewEl.innerHTML = "";
        var err = document.createElement("div");
        err.className = "preview-note";
        err.textContent = String(e);
        previewEl.appendChild(err);
      });
    }, 70);
  }

  function renderHistoryPreview(data) {
    previewEl.innerHTML = "";
    previewEl.scrollTop = 0;
    if (data.kind === "image") {
      if (data.image_data_url) {
        var img = document.createElement("img");
        img.className = "preview-img";
        img.alt = "Gambar dari riwayat clipboard";
        img.src = data.image_data_url;
        previewEl.appendChild(img);
      } else {
        var noimg = document.createElement("div");
        noimg.className = "preview-note";
        noimg.textContent = "Gambar ini tidak bisa ditampilkan.";
        previewEl.appendChild(noimg);
      }
      return;
    }
    if (data.sensitive && (data.text === null || data.text === undefined)) {
      var masked = document.createElement("div");
      masked.className = "preview-masked";
      var note = document.createElement("p");
      note.textContent = "Isi disamarkan karena mirip sandi atau token.";
      masked.appendChild(note);
      var btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = "Tampilkan";
      btn.addEventListener("click", function () {
        revealed = true;
        renderPreview();
        qEl.focus();
      });
      masked.appendChild(btn);
      previewEl.appendChild(masked);
      return;
    }
    var text = document.createElement("div");
    text.className = "preview-text";
    text.textContent = data.text || "";
    previewEl.appendChild(text);
  }

  function load() {
    var seq = ++loadSeq;
    var query = qEl.value.trim() || null;
    var jobs = [invoke("list_items", { query: query })];
    if (historyEnabled()) {
      jobs.push(invoke("list_history", { query: query }));
    } else {
      jobs.push(Promise.resolve([]));
    }
    Promise.all(jobs)
      .then(function (res) {
        if (seq !== loadSeq) return;
        items = res[0] || [];
        histories = res[1] || [];
        entries = items.map(function (item) { return { type: "item", item: item }; })
          .concat(histories.map(function (hist) { return { type: "history", hist: hist }; }));
        selected = 0;
        revealed = false;
        previewKey = null;
        previewCache = {};
        render();
      })
      .catch(function (e) {
        if (seq !== loadSeq) return;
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
    // Setting dulu (lebar daftar, status riwayat), baru daftar.
    invoke("get_settings")
      .then(applySettings)
      .catch(function () { updatePauseBtn(); })
      .then(function () {
        load();
        // Hotkey item terakhir menitipkan templat List/Open untuk
        // dipilih/dikonfirmasi di panel.
        return invoke("take_pending_macro_item").then(function (itemId) {
          if (itemId !== null && itemId !== undefined) {
            startMacroFlow(itemId, "paste");
          }
        }).catch(function () {});
      });
    qEl.focus();
    qEl.select();
  }

  function pasteSelected() {
    var entry = entries[selected];
    if (!entry) return;
    showMessage("");
    if (entry.type === "item") {
      startMacroFlow(entry.item.id, "paste");
    } else {
      invoke("paste_history", { id: entry.hist.id }).catch(function (e) {
        showMessage(String(e));
      });
    }
  }

  function copySelected() {
    var entry = entries[selected];
    if (!entry) return;
    showMessage("");
    if (entry.type === "item") {
      // Salin hasil olahan; List ditanyakan, aksi tidak dijalankan.
      startMacroFlow(entry.item.id, "copy");
    } else {
      invoke("copy_history", { id: entry.hist.id }).catch(function (e) {
        showMessage(String(e));
      });
    }
  }

  // ---------- alur makro: pilih List, konfirmasi Open ----------

  function startMacroFlow(itemId, mode) {
    macroFlow = { itemId: itemId, mode: mode, choices: [] };
    advanceMacroFlow(false);
  }

  function advanceMacroFlow(openConfirmed) {
    if (!macroFlow) return;
    var cmd = macroFlow.mode === "copy" ? "copy_item" : "paste_item";
    var args = { id: macroFlow.itemId, choices: macroFlow.choices };
    if (macroFlow.mode !== "copy") args.openConfirmed = !!openConfirmed;
    invoke(cmd, args)
      .then(function (step) {
        if (!macroFlow) return;
        if (step.kind === "list") {
          showListPrompt(step.options || []);
        } else if (step.kind === "open") {
          showOpenPrompt(step.targets || []);
        } else {
          macroFlow = null;
          hidePrompt();
          // Panel disembunyikan Rust sesudah tempel/salin jalan.
        }
      })
      .catch(function (e) {
        macroFlow = null;
        hidePrompt();
        showMessage(String(e));
      });
  }

  function hidePrompt() {
    promptEl.hidden = true;
  }

  function cancelMacroFlow() {
    macroFlow = null;
    hidePrompt();
    invoke("cancel_macro").catch(function () {});
    qEl.focus();
  }

  function showListPrompt(options) {
    promptSelected = 0;
    promptTitleEl.textContent = "Pilih yang akan " +
      (macroFlow && macroFlow.mode === "copy" ? "disalin" : "ditempel");
    promptHintEl.textContent = "Panah dan Enter memilih, Esc batal";
    promptConfirmBtn.hidden = true;
    renderListPrompt(options);
    promptEl.hidden = false;
  }

  function renderListPrompt(options) {
    promptBodyEl.innerHTML = "";
    options.forEach(function (option, idx) {
      var row = document.createElement("div");
      row.className = "macro-option" + (idx === promptSelected ? " sel" : "");
      var num = document.createElement("span");
      num.className = "num";
      num.textContent = idx < 9 ? String(idx + 1) : "";
      row.appendChild(num);
      var text = document.createElement("span");
      text.className = "macro-option-text";
      text.textContent = option === "" ? "(kosong)" : option;
      row.appendChild(text);
      row.addEventListener("mouseenter", function () {
        promptSelected = idx;
        renderListPrompt(options);
      });
      row.addEventListener("click", function () {
        chooseListOption(idx);
      });
      promptBodyEl.appendChild(row);
    });
    var selEl = promptBodyEl.querySelector(".macro-option.sel");
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
    if (macroFlow) macroFlow.options = options;
  }

  function chooseListOption(idx) {
    if (!macroFlow) return;
    macroFlow.choices.push(idx);
    advanceMacroFlow(false);
  }

  function showOpenPrompt(targets) {
    promptTitleEl.textContent = "Buka target ini?";
    promptHintEl.textContent = "Enter membuka, Esc batal. Belum ada yang dijalankan.";
    promptConfirmBtn.hidden = false;
    promptBodyEl.innerHTML = "";
    targets.forEach(function (target) {
      var row = document.createElement("div");
      row.className = "macro-target";
      row.textContent = target;
      promptBodyEl.appendChild(row);
    });
    var note = document.createElement("p");
    note.className = "preview-note";
    note.textContent = "Templat ini membuka file, alamat web, atau program di atas, " +
      "lalu melanjutkan urutan tempelnya. Batal berarti tidak ada yang dibuka dan tidak ada yang ditempel.";
    promptBodyEl.appendChild(note);
    promptEl.hidden = false;
    promptConfirmBtn.focus();
  }

  promptCancelBtn.addEventListener("click", cancelMacroFlow);
  promptConfirmBtn.addEventListener("click", function () {
    hidePrompt();
    advanceMacroFlow(true);
  });

  qEl.addEventListener("input", function () {
    clearTimeout(debounce);
    debounce = setTimeout(load, 80);
  });

  document.addEventListener("keydown", function (ev) {
    if (macroFlow && !promptEl.hidden) {
      if (ev.key === "Escape") {
        ev.preventDefault();
        cancelMacroFlow();
      } else if (!promptConfirmBtn.hidden) {
        if (ev.key === "Enter") {
          ev.preventDefault();
          hidePrompt();
          advanceMacroFlow(true);
        }
      } else {
        var options = macroFlow.options || [];
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          promptSelected = Math.min(promptSelected + 1, options.length - 1);
          renderListPrompt(options);
        } else if (ev.key === "ArrowUp") {
          ev.preventDefault();
          promptSelected = Math.max(promptSelected - 1, 0);
          renderListPrompt(options);
        } else if (ev.key === "Enter") {
          ev.preventDefault();
          chooseListOption(promptSelected);
        } else if (/^[1-9]$/.test(ev.key)) {
          var idx = Number(ev.key) - 1;
          if (idx < options.length) {
            ev.preventDefault();
            chooseListOption(idx);
          }
        }
      }
      return;
    }
    if (ev.key === "Escape") {
      ev.preventDefault();
      invoke("hide_panel").catch(function () {});
    } else if (ev.key === "ArrowDown") {
      ev.preventDefault();
      selectEntry(Math.min(selected + 1, entries.length - 1));
      render();
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      selectEntry(Math.max(selected - 1, 0));
      render();
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      pasteSelected();
    } else if ((ev.ctrlKey || ev.metaKey) && (ev.key === "c" || ev.key === "C")) {
      // Salin entri terpilih, kecuali pengguna sedang menyalin
      // teks pencarian yang ia tandai sendiri.
      var selText = qEl.value.substring(qEl.selectionStart || 0, qEl.selectionEnd || 0);
      if (!selText) {
        ev.preventDefault();
        copySelected();
      }
    } else if (/^[1-9]$/.test(ev.key) && (ev.altKey || qEl.value.trim() === "")) {
      // Angka cepat: Alt+angka selalu, angka polos saat pencarian kosong.
      var idx = Number(ev.key) - 1;
      if (idx < entries.length) {
        ev.preventDefault();
        selectEntry(idx);
        render();
        pasteSelected();
      }
    }
  });

  var pauseBusy = false;
  pauseBtn.addEventListener("click", function () {
    if (!historyEnabled() || pauseBusy) return;
    pauseBusy = true;
    var next = !settings.history_paused;
    invoke("set_history_paused", { paused: next })
      .then(function () {
        settings.history_paused = next;
        updatePauseBtn();
        qEl.focus();
      })
      .catch(function (e) {
        showMessage(String(e));
      })
      .then(function () { pauseBusy = false; });
  });

  document.getElementById("manage").addEventListener("click", function () {
    invoke("open_main").catch(function () {});
  });

  // Pembatas kolom: seret untuk mengubah lebar daftar, simpan sesudahnya.
  var dividerSaveTimer = null;
  dividerEl.addEventListener("mousedown", function (ev) {
    ev.preventDefault();
    var startX = ev.clientX;
    var startWidth = leftEl.getBoundingClientRect().width;
    document.body.classList.add("dragging-divider");

    function onMove(moveEv) {
      var max = Math.max(220, window.innerWidth - 260);
      var width = Math.min(max, Math.max(200, startWidth + (moveEv.clientX - startX)));
      leftEl.style.width = Math.round(width) + "px";
    }
    function onUp() {
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseup", onUp);
      document.body.classList.remove("dragging-divider");
      clearTimeout(dividerSaveTimer);
      dividerSaveTimer = setTimeout(function () {
        invoke("save_panel_list_width", {
          width: Math.round(leftEl.getBoundingClientRect().width),
        }).catch(function () {});
      }, 250);
    }
    document.addEventListener("mousemove", onMove);
    document.addEventListener("mouseup", onUp);
  });

  // Pegangan tepi/sudut: seret ukuran jendela lewat Rust. Ukuran hanya
  // disimpan bila resize terjadi sesudah pegangan benar-benar diseret,
  // supaya ukuran bawaan saat panel dibuka tidak menimpa yang tersimpan.
  var resizeSaveUntil = 0;
  var sizeSaveTimer = null;
  var resizeDir = null;
  Array.prototype.forEach.call(document.querySelectorAll(".rz"), function (handle) {
    handle.addEventListener("mousedown", function (ev) {
      ev.preventDefault();
      resizeSaveUntil = Date.now() + 2000;
      resizeDir = handle.getAttribute("data-dir");
    });
  });
  window.addEventListener("mousemove", function (ev) {
    if (!resizeDir) return;
    resizeSaveUntil = Date.now() + 2000;
    invoke("start_resize", {
      direction: resizeDir,
      dx: ev.movementX || 0,
      dy: ev.movementY || 0
    }).catch(function () {});
  });
  window.addEventListener("mouseup", function () { resizeDir = null; });
  window.addEventListener("resize", function () {
    if (Date.now() > resizeSaveUntil) return;
    // Seretan panjang: tiap resize memperpanjang jendelanya.
    resizeSaveUntil = Date.now() + 2000;
    clearTimeout(sizeSaveTimer);
    sizeSaveTimer = setTimeout(function () {
      invoke("save_window_size", {
        label: "panel",
        width: window.innerWidth,
        height: window.innerHeight,
      }).catch(function () {});
    }, 300);
  });

  window.addEventListener("focus", refreshOnShow);
  document.addEventListener("DOMContentLoaded", refreshOnShow);
  refreshOnShow();
})();
