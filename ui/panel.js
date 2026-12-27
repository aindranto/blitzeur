// Quick Panel: cari templat dan riwayat clipboard, pilih dengan
// panah atau angka, Enter tempel. Pratinjau lengkap di kolom kanan.
(function () {
  var invoke = window.BZ.invoke;
  var t = window.BZ.t;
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
  // Single-flight frontend: klik, Enter, angka cepat, salin, dan
  // riwayat tidak memulai aksi kedua selama aksi pertama jalan
  // atau prompt makro menunggu.
  var actionBusy = false;

  var settings = null;
  var folders = [];
  var items = [];
  var histories = [];
  var historyHasMore = false;
  var historyNextOffset = 0;
  var historyLoadingMore = false;
  var branches = [];
  // Cabang tree yang tertutup, key -> true. Tersimpan di setting
  // dan berbagi dengan jendela utama.
  var closedBranches = {};
  var searching = false;
  // Baris terlihat: {type:"branch"|"item"|"history", ...}.
  // Saat mencari daftarnya datar tanpa baris cabang.
  var entries = [];
  var selected = 0;
  // Sesudah navigasi keyboard, hover diabaikan sampai mouse
  // benar-benar bergerak. Kursor diam di atas daftar sesudah
  // render tidak boleh merebut pilihan dari panah.
  var keyboardNav = false;
  var lastMouseX = null;
  var lastMouseY = null;
  var debounce = null;
  var loadSeq = 0;
  var listLoading = true;

  // Pratinjau riwayat diambil async; token memastikan respons lama
  // tidak menimpa pilihan yang lebih baru.
  var previewKey = null;
  var previewToken = 0;
  var previewCache = {};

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
    if (item.pinned) return t("pinned");
    return item.folder_name || t("noFolder");
  }

  function historyEnabled() {
    return !!(settings && settings.history_enabled);
  }

  function updatePauseBtn() {
    if (settings && settings.history_privacy_notice_pending) {
      pauseBtn.textContent = t("historyWaiting");
      pauseBtn.disabled = true;
      pauseBtn.className = "paused";
      pauseBtn.title = t("recordingWaitingPrivacy");
      return;
    }
    if (!historyEnabled()) {
      pauseBtn.textContent = t("historyOff");
      pauseBtn.disabled = true;
      pauseBtn.className = "";
      pauseBtn.title = t("historyOffTitle");
      return;
    }
    pauseBtn.disabled = false;
    if (settings.history_paused) {
      pauseBtn.textContent = t("resumeRecording");
      pauseBtn.className = "paused";
      pauseBtn.title = t("pausedTitle");
    } else {
      pauseBtn.textContent = t("pauseRecording");
      pauseBtn.className = "";
      pauseBtn.title = t("pauseTitle");
    }
  }

  function applySettings(s) {
    settings = s;
    window.BZ.setLanguage(s && s.language);
    window.BZ.setTheme(s && s.theme);
    closedBranches = {};
    (s && s.tree_closed ? s.tree_closed : []).forEach(function (key) {
      closedBranches[key] = true;
    });
    if (s && s.panel_list_width) {
      leftEl.style.width = Math.round(s.panel_list_width) + "px";
    }
    updatePauseBtn();
  }

  function selectEntry(idx) {
    selected = idx;
  }

  // Pindah pilihan tanpa menggambar ulang daftar: cukup kelas sel,
  // pratinjau, dan geser baris terpilih ke pandangan. Menggambar
  // ulang mengganti elemen baris di tengah klik sehingga pasangan
  // tekan-lepas putus, dan baris baru di bawah kursor diam menerima
  // hover hantu yang menarik pilihan balik dari panah.
  // Pembaca layar mengikuti pilihan lewat aria-selected dan
  // aria-activedescendant; fokus tetap di kolom pencarian.
  function syncListAria() {
    if (!entries.length) {
      listEl.removeAttribute("aria-activedescendant");
      qEl.removeAttribute("aria-activedescendant");
      return;
    }
    var id = "panel-row-" + selected;
    listEl.setAttribute("aria-activedescendant", id);
    qEl.setAttribute("aria-activedescendant", id);
  }

  function moveSelection(idx) {
    if (!entries.length) return;
    idx = Math.max(0, Math.min(idx, entries.length - 1));
    selectEntry(idx);
    var selEl = null;
    Array.prototype.forEach.call(listEl.querySelectorAll(".panel-row"), function (row) {
      var isSel = Number(row.getAttribute("data-idx")) === idx;
      row.classList.toggle("sel", isSel);
      row.setAttribute("aria-selected", isSel ? "true" : "false");
      if (isSel) selEl = row;
    });
    syncListAria();
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
    renderPreview();
  }

  function hoverSelect(idx) {
    if (keyboardNav || idx === selected) return;
    moveSelection(idx);
  }

  // Mouse yang sungguhan bergerak mengakhiri mode keyboard.
  // Gerakan nol (peristiwa sesudah render/scroll) tidak dihitung.
  document.addEventListener("mousemove", function (ev) {
    var moved = (ev.movementX || ev.movementY) ||
      (lastMouseX !== null &&
        (ev.clientX !== lastMouseX || ev.clientY !== lastMouseY));
    lastMouseX = ev.clientX;
    lastMouseY = ev.clientY;
    if (moved) keyboardNav = false;
  });

  function isPasteable(entry) {
    return !!entry && entry.type !== "branch" && entry.type !== "loadmore";
  }

  // Susun ulang baris terlihat dari data terakhir. preserveKey
  // menjaga pilihan pada baris yang sama sesudah cabang
  // dibuka-tutup; tanpa itu pilihan ke baris tempel pertama.
  function rebuildEntries(preserveKey) {
    if (searching) {
      branches = [];
      entries = items.map(function (item) { return { type: "item", item: item }; })
        .concat(histories.map(function (hist) { return { type: "history", hist: hist }; }));
      if (historyHasMore) entries.push({ type: "loadmore", branchKey: "history" });
    } else {
      branches = window.BZ.buildTree(
        folders, items, historyEnabled() ? histories : null);
      entries = window.BZ.visibleRows(branches, closedBranches);
      if (historyHasMore && historyEnabled() && !closedBranches.history) {
        entries.push({ type: "loadmore", branchKey: "history" });
      }
    }
    var idx = -1;
    if (preserveKey) {
      for (var i = 0; i < entries.length; i++) {
        if (window.BZ.rowKey(entries[i]) === preserveKey) { idx = i; break; }
      }
    }
    if (idx === -1) {
      idx = 0;
      for (var j = 0; j < entries.length; j++) {
        if (isPasteable(entries[j])) { idx = j; break; }
      }
    }
    selected = entries.length ? Math.min(idx, entries.length - 1) : 0;
    previewKey = null;
  }

  function toggleBranch(key) {
    if (closedBranches[key]) delete closedBranches[key];
    else closedBranches[key] = true;
    invoke("save_tree_closed", { keys: Object.keys(closedBranches) })
      .catch(function () {});
    rebuildEntries("branch:" + key);
    render();
  }

  function render() {
    listEl.innerHTML = "";
    if (entries.length === 0) {
      var empty = document.createElement("div");
      empty.className = "panel-empty";
      if (searching) {
        empty.textContent = t("noMatch");
      } else if (historyEnabled()) {
        empty.textContent = t("noTemplatesHistoryEmpty");
      } else {
        empty.textContent = t("noTemplates");
      }
      listEl.appendChild(empty);
      syncListAria();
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
    var badge = 0; // badge 1-9 hanya untuk baris yang bisa ditempel
    entries.forEach(function (entry, idx) {
      if (searching) {
        var group = entry.type === "item" ? groupLabel(entry.item) : t("historyBranch");
        if (group !== lastGroup) {
          lastGroup = group;
          var sec = document.createElement("div");
          sec.className = "panel-sec";
          sec.setAttribute("role", "presentation");
          sec.textContent = group;
          listEl.appendChild(sec);
        }
      }

      var row = document.createElement("div");
      row.id = "panel-row-" + idx;
      row.setAttribute("data-idx", String(idx));
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", idx === selected ? "true" : "false");

      if (entry.type === "branch") {
        var branch = entry.branch;
        row.className = "panel-row tree-branch" + (idx === selected ? " sel" : "");
        row.setAttribute("aria-expanded", entry.open ? "true" : "false");
        var chev = window.BZ.icon("chevron");
        chev.className += " tree-chevron" + (entry.open ? " open" : "");
        row.appendChild(chev);
        row.appendChild(window.BZ.icon(
          branch.kind === "history" ? "history" : "folder"));
        var bname = document.createElement("span");
        bname.className = "nm tree-branch-name";
        bname.textContent = branch.label;
        row.appendChild(bname);
        var bmeta = document.createElement("span");
        bmeta.className = "meta";
        bmeta.textContent = String(branch.children.length);
        row.appendChild(bmeta);
        row.addEventListener("mouseenter", function () {
          hoverSelect(idx);
        });
        row.addEventListener("click", function () {
          selectEntry(idx);
          toggleBranch(branch.key);
        });
        listEl.appendChild(row);

        // Cabang riwayat terbuka tapi kosong: beri tahu, jangan diam.
        if (branch.kind === "history" && entry.open && branch.children.length === 0) {
          var note = document.createElement("div");
          note.className = "panel-empty small tree-note";
          note.textContent = settings && settings.history_paused
            ? t("historyPausedEmpty")
            : t("historyEmpty");
          listEl.appendChild(note);
        }
        return;
      }

      if (entry.type === "loadmore") {
        row.className = "panel-row panel-loadmore" + (searching ? "" : " tree-child") +
          (idx === selected ? " sel" : "");
        var more = document.createElement("span");
        more.className = "nm";
        more.textContent = t("loadMore");
        row.appendChild(more);
        row.addEventListener("mouseenter", function () { hoverSelect(idx); });
        row.addEventListener("click", function () {
          selectEntry(idx);
          loadMoreHistory();
        });
        listEl.appendChild(row);
        return;
      }

      badge++;
      row.className = "panel-row" + (searching ? "" : " tree-child") +
        (idx === selected ? " sel" : "");

      var num = document.createElement("span");
      num.className = "num";
      num.textContent = badge <= 9 ? String(badge) : "";
      row.appendChild(num);
      if (!searching) {
        row.appendChild(window.BZ.icon(entry.type === "history" ? "history" : "doc"));
      }

      var nm = document.createElement("span");
      nm.className = "nm";
      var meta = document.createElement("span");
      meta.className = "meta";
      if (entry.type === "item") {
        nm.textContent = entry.item.name;
        if (entry.item.pinned && entry.branchKey !== "pinned") {
          var pinTag = document.createElement("span");
          pinTag.className = "pin-tag";
          pinTag.textContent = t("pinnedTag");
          row.appendChild(nm);
          row.appendChild(pinTag);
          nm = null;
        }
        meta.textContent = "";
      } else {
        nm.textContent = window.BZ.historyLabel(entry.hist);
        if (entry.hist.pinned) {
          var pin = document.createElement("span");
          pin.className = "pin-tag";
          pin.textContent = t("pinnedTag");
          row.appendChild(nm);
          row.appendChild(pin);
          nm = null;
        }
        meta.textContent = window.BZ.relTime(entry.hist.created_at);
      }
      if (nm) row.appendChild(nm);
      row.appendChild(meta);

      row.addEventListener("mouseenter", function () {
        hoverSelect(idx);
      });
      row.addEventListener("click", function () {
        selectEntry(idx);
        pasteSelected();
      });
      listEl.appendChild(row);
    });

    syncListAria();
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
    if (entry.type === "loadmore") {
      if (previewKey === "loadmore") return;
      previewKey = "loadmore";
      previewToken++;
      setPreviewHead(t("historyBranch"), "");
      previewEl.innerHTML = "";
      var moreNote = document.createElement("div");
      moreNote.className = "preview-note";
      moreNote.textContent = t("loadMore");
      previewEl.appendChild(moreNote);
      return;
    }
    if (entry.type === "branch") {
      var branch = entry.branch;
      var bkey = "branch:" + branch.key + ":" + branch.children.length +
        (entry.open ? ":open" : ":closed");
      if (bkey === previewKey) return;
      previewKey = bkey;
      previewToken++;
      var unit = branch.kind === "history" ? t("historyEntriesUnit") : t("templatesUnit");
      setPreviewHead(branch.label,
        branch.children.length + " " + unit +
        (entry.open ? "" : t("closedSuffix")));
      previewEl.innerHTML = "";
      if (branch.children.length === 0) {
        var bnote = document.createElement("div");
        bnote.className = "preview-note";
        bnote.textContent = branch.kind === "history"
          ? t("historyEmpty")
          : t("folderEmptyManage");
        previewEl.appendChild(bnote);
      } else {
        branch.children.forEach(function (child) {
          var line = document.createElement("div");
          line.className = "preview-tree-line";
          line.textContent = child.type === "item"
            ? child.item.name
            : window.BZ.historyLabel(child.hist);
          previewEl.appendChild(line);
        });
      }
      var bhint = document.createElement("div");
      bhint.className = "preview-note";
      bhint.textContent = entry.open
        ? t("branchCloseHint")
        : t("branchOpenHint");
      previewEl.appendChild(bhint);
      previewEl.scrollTop = 0;
      return;
    }
    var key = entry.type + ":" +
      (entry.type === "item" ? entry.item.id : entry.hist.id);
    if (key === previewKey) return;
    previewKey = key;
    var token = ++previewToken;

    if (entry.type === "item") {
      var item = entry.item;
      var parts = [item.folder_name || t("noFolder")];
      if (item.pinned) parts.push(t("pinnedTag"));
      setPreviewHead(item.name, parts.join(" · "));
      previewEl.innerHTML = "";
      var loadingItem = document.createElement("div");
      loadingItem.className = "preview-note";
      loadingItem.textContent = t("processingMacro");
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
            body.textContent = data.text || t("empty");
            previewEl.appendChild(body);
            if (data.unknown && data.unknown.length) {
              var warn = document.createElement("div");
              warn.className = "preview-warn";
              warn.textContent = t("unknownMacro", { names: data.unknown.join(", ") });
              previewEl.appendChild(warn);
            }
            if (data.has_list) {
              var note = document.createElement("div");
              note.className = "preview-note";
              note.textContent = t("enterShowsChoices");
              previewEl.appendChild(note);
            }
            if (data.open_targets && data.open_targets.length) {
              var note2 = document.createElement("div");
              note2.className = "preview-note";
              note2.textContent = t("enterAsksOpenConfirm");
              previewEl.appendChild(note2);
            }
            previewEl.scrollTop = 0;
          })
          .catch(function () {
            if (token !== previewToken) return;
            // Sama seperti editor: gagal pratinjau tampil pesan
            // manusia, bukan rumus makro mentah.
            previewEl.innerHTML = "";
            var failed = document.createElement("div");
            failed.className = "preview-note";
            failed.textContent = t("previewFailed");
            previewEl.appendChild(failed);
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
    if (hist.pinned) hparts.push(t("pinnedTag"));
    setPreviewHead(window.BZ.historyLabel(hist), hparts.join(" · "));

    if (previewCache[key]) {
      renderHistoryPreview(previewCache[key]);
      return;
    }
    previewEl.innerHTML = "";
    var loading = document.createElement("div");
    loading.className = "preview-note";
    loading.textContent = t("loadingPreview");
    previewEl.appendChild(loading);

    // Jeda singkat: menyapu daftar dengan mouse tidak membanjiri IPC,
    // apalagi pratinjau gambar yang data URL-nya besar.
    setTimeout(function () {
      if (token !== previewToken) return;
      invoke("get_history_preview", { id: hist.id })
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
        err.textContent = window.BZ.friendlyError(e);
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
        img.alt = t("imageAlt");
        img.src = data.image_data_url;
        previewEl.appendChild(img);
      } else {
        var noimg = document.createElement("div");
        noimg.className = "preview-note";
        noimg.textContent = t("imageCannotShow");
        previewEl.appendChild(noimg);
      }
      return;
    }
    var text = document.createElement("div");
    text.className = "preview-text";
    text.textContent = data.text || "";
    previewEl.appendChild(text);
  }

  function load() {
    var seq = ++loadSeq;
    listLoading = true;
    listEl.setAttribute("aria-busy", "true");
    previewKey = null;
    previewToken++;
    previewNameEl.textContent = "";
    previewMetaEl.textContent = "";
    previewEl.innerHTML = "";
    var loading = document.createElement("div");
    loading.className = "preview-note";
    loading.textContent = t("loadingList");
    previewEl.appendChild(loading);
    var query = qEl.value.trim() || null;
    searching = !!query;
    historyHasMore = false;
    historyNextOffset = 0;
    var jobs = [window.BZ.invokeRetry("list_folders"), window.BZ.invokeRetry("list_items", { query: query })];
    if (historyEnabled()) {
      jobs.push(window.BZ.invokeRetry("list_history", { query: query, limit: 20, offset: 0 }));
    } else {
      jobs.push(Promise.resolve(null));
    }
    Promise.all(jobs)
      .then(function (res) {
        if (seq !== loadSeq) return;
        folders = res[0] || [];
        items = res[1] || [];
        var page = res[2] || {};
        histories = page.entries || [];
        historyHasMore = !!page.has_more;
        historyNextOffset = page.next_offset || 0;
        previewCache = {};
        listLoading = false;
        listEl.removeAttribute("aria-busy");
        rebuildEntries(null);
        render();
      })
      .catch(function () {
        if (seq !== loadSeq) return;
        listLoading = false;
        listEl.removeAttribute("aria-busy");
        entries = [];
        render();
        showMessage(t("loadFailed"));
      });
  }

  function loadMoreHistory() {
    if (!historyHasMore || historyLoadingMore || !historyEnabled()) return;
    historyLoadingMore = true;
    var query = qEl.value.trim() || null;
    var seq = loadSeq;
    invoke("list_history", { query: query, limit: 20, offset: historyNextOffset })
      .then(function (page) {
        if (seq !== loadSeq) return;
        var added = (page && page.entries) || [];
        histories = histories.concat(added);
        historyHasMore = !!(page && page.has_more);
        historyNextOffset = (page && page.next_offset) || historyNextOffset;
        rebuildEntries(added.length ? "history:" + added[0].id : null);
        render();
      })
      .catch(function (e) { showMessage(window.BZ.friendlyError(e)); })
      .then(function () { historyLoadingMore = false; });
  }

  function refreshOnShow() {
    if (macroFlow && !promptEl.hidden) {
      // Prompt List/Open masih menunggu: jangan muat ulang daftar
      // atau rebut fokus dari tombol prompt.
      return;
    }
    if (!macroFlow) actionBusy = false;
    window.BZ.invokeRetry("take_pending_message")
      .then(function (msg) {
        showMessage(msg || "");
      })
      .catch(function () {});
    qEl.value = "";
    // Setting dulu (lebar daftar, status riwayat), baru daftar.
    window.BZ.invokeRetry("get_settings")
      .then(applySettings)
      .catch(function () { updatePauseBtn(); })
      .then(function () {
        load();
        // Hotkey item terakhir menitipkan templat List/Open untuk
        // dipilih/dikonfirmasi di panel.
        return window.BZ.invokeRetry("take_pending_macro_item").then(function (itemId) {
          if (itemId !== null && itemId !== undefined) {
            startMacroFlow(itemId, "paste");
          }
        }).catch(function () {});
      });
    qEl.focus();
    qEl.select();
  }

  function pasteSelected() {
    if (listLoading || actionBusy || macroFlow) return;
    var entry = entries[selected];
    if (!isPasteable(entry)) return;
    showMessage("");
    actionBusy = true;
    if (entry.type === "item") {
      startMacroFlow(entry.item.id, "paste");
    } else {
      invoke("paste_history", { id: entry.hist.id }).catch(function (e) {
        actionBusy = false;
        showMessage(window.BZ.friendlyError(e));
      });
      // Sukses: panel disembunyikan backend. actionBusy dibuka
      // lagi saat panel tampil berikutnya.
    }
  }

  function copySelected() {
    if (listLoading || actionBusy || macroFlow) return;
    var entry = entries[selected];
    if (!isPasteable(entry)) return;
    showMessage("");
    actionBusy = true;
    if (entry.type === "item") {
      // Salin hasil olahan; List ditanyakan, aksi tidak dijalankan.
      startMacroFlow(entry.item.id, "copy");
    } else {
      invoke("copy_history", { id: entry.hist.id })
        .catch(function (e) {
          showMessage(window.BZ.friendlyError(e));
        })
        .then(function () { actionBusy = false; });
    }
  }

  // ---------- alur makro: pilih List, konfirmasi Open ----------

  function startMacroFlow(itemId, mode) {
    if (macroFlow) return;
    actionBusy = true;
    macroFlow = { itemId: itemId, mode: mode, choices: [], inFlight: false };
    advanceMacroFlow(false);
  }

  function advanceMacroFlow(openConfirmed) {
    if (!macroFlow || macroFlow.inFlight) return;
    macroFlow.inFlight = true;
    actionBusy = true;
    var flow = macroFlow;
    var cmd = flow.mode === "copy" ? "copy_item" : "paste_item";
    var args = { id: flow.itemId, choices: flow.choices.slice() };
    if (flow.mode !== "copy") args.openConfirmed = !!openConfirmed;
    invoke(cmd, args)
      .then(function (step) {
        if (macroFlow !== flow) return;
        flow.inFlight = false;
        if (step.kind === "list") {
          actionBusy = false;
          showListPrompt(step.options || []);
        } else if (step.kind === "open") {
          actionBusy = false;
          showOpenPrompt(step.targets || []);
        } else {
          macroFlow = null;
          hidePrompt();
          // Panel disembunyikan Rust. actionBusy tetap sampai
          // panel tampil lagi, backend juga menjaga thread tempel.
        }
      })
      .catch(function (e) {
        if (macroFlow !== flow) return;
        macroFlow = null;
        actionBusy = false;
        hidePrompt();
        showMessage(window.BZ.friendlyError(e));
      });
  }

  function hidePrompt() {
    promptEl.hidden = true;
  }

  function cancelMacroFlow() {
    if (macroFlow && macroFlow.inFlight) return;
    macroFlow = null;
    actionBusy = false;
    hidePrompt();
    invoke("cancel_macro").catch(function () {});
    qEl.focus();
  }

  function showListPrompt(options) {
    promptSelected = 0;
    promptTitleEl.textContent = t(
      macroFlow && macroFlow.mode === "copy" ? "chooseToCopy" : "chooseToPaste");
    promptHintEl.textContent = t("listPromptHint");
    promptConfirmBtn.hidden = true;
    renderListPrompt(options);
    promptEl.hidden = false;
    promptBodyEl.focus();
  }

  function renderListPrompt(options) {
    promptBodyEl.innerHTML = "";
    promptBodyEl.setAttribute("role", "listbox");
    promptBodyEl.setAttribute("aria-label", promptTitleEl.textContent);
    options.forEach(function (option, idx) {
      var row = document.createElement("div");
      row.id = "macro-option-" + idx;
      row.className = "macro-option" + (idx === promptSelected ? " sel" : "");
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", idx === promptSelected ? "true" : "false");
      var num = document.createElement("span");
      num.className = "num";
      num.textContent = idx < 9 ? String(idx + 1) : "";
      row.appendChild(num);
      var text = document.createElement("span");
      text.className = "macro-option-text";
      text.textContent = option === "" ? t("empty") : option;
      row.appendChild(text);
      row.setAttribute("data-idx", String(idx));
      row.addEventListener("mouseenter", function () {
        if (keyboardNav) return;
        movePromptSelection(idx);
      });
      row.addEventListener("click", function () {
        chooseListOption(idx);
      });
      promptBodyEl.appendChild(row);
    });
    if (options.length) {
      promptBodyEl.setAttribute(
        "aria-activedescendant", "macro-option-" + promptSelected);
    } else {
      promptBodyEl.removeAttribute("aria-activedescendant");
    }
    var selEl = promptBodyEl.querySelector(".macro-option.sel");
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
    if (macroFlow) macroFlow.options = options;
  }

  // Pindah pilihan langkah List tanpa menggambar ulang opsinya.
  function movePromptSelection(idx) {
    var options = (macroFlow && macroFlow.options) || [];
    if (!options.length) return;
    promptSelected = Math.max(0, Math.min(idx, options.length - 1));
    var selEl = null;
    Array.prototype.forEach.call(
      promptBodyEl.querySelectorAll(".macro-option"), function (row) {
        var isSel = Number(row.getAttribute("data-idx")) === promptSelected;
        row.classList.toggle("sel", isSel);
        row.setAttribute("aria-selected", isSel ? "true" : "false");
        if (isSel) selEl = row;
      });
    promptBodyEl.setAttribute(
      "aria-activedescendant", "macro-option-" + promptSelected);
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
  }

  function chooseListOption(idx) {
    if (!macroFlow || macroFlow.inFlight || actionBusy) return;
    macroFlow.choices.push(idx);
    advanceMacroFlow(false);
  }

  function showOpenPrompt(targets) {
    promptTitleEl.textContent = t("openTargetTitle");
    promptHintEl.textContent = t("openPromptHint");
    promptConfirmBtn.hidden = false;
    promptBodyEl.removeAttribute("role");
    promptBodyEl.removeAttribute("aria-label");
    promptBodyEl.removeAttribute("aria-activedescendant");
    promptBodyEl.innerHTML = "";
    targets.forEach(function (target) {
      var row = document.createElement("div");
      row.className = "macro-target";
      row.textContent = target;
      promptBodyEl.appendChild(row);
    });
    var note = document.createElement("p");
    note.className = "preview-note";
note.textContent = t("openPromptNote");
    promptBodyEl.appendChild(note);
    promptEl.hidden = false;
    promptConfirmBtn.focus();
  }

  promptCancelBtn.addEventListener("click", cancelMacroFlow);
  promptConfirmBtn.addEventListener("click", function () {
    if (!macroFlow || macroFlow.inFlight || actionBusy) return;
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
        if (!ev.repeat) cancelMacroFlow();
      } else if (!promptConfirmBtn.hidden) {
        if (ev.key === "Enter") {
          ev.preventDefault();
          if (ev.repeat) return;
          // Enter mengikuti fokus. Fokus hilang tidak berarti setuju.
          if (document.activeElement === promptCancelBtn) {
            cancelMacroFlow();
          } else if (document.activeElement === promptConfirmBtn) {
            if (!macroFlow.inFlight && !actionBusy) {
              hidePrompt();
              advanceMacroFlow(true);
            }
          }
        }
      } else {
        var options = macroFlow.options || [];
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          keyboardNav = true;
          movePromptSelection(promptSelected + 1);
        } else if (ev.key === "ArrowUp") {
          ev.preventDefault();
          keyboardNav = true;
          movePromptSelection(promptSelected - 1);
        } else if (ev.key === "Enter") {
          ev.preventDefault();
          if (ev.repeat) return;
          if (document.activeElement === promptCancelBtn) {
            cancelMacroFlow();
          } else if (document.activeElement === promptBodyEl) {
            chooseListOption(promptSelected);
          }
        } else if (/^[1-9]$/.test(ev.key)) {
          if (ev.repeat) return;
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
      keyboardNav = true;
      moveSelection(selected + 1);
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      keyboardNav = true;
      moveSelection(selected - 1);
    } else if (ev.key === "ArrowRight") {
      var rightEntry = entries[selected];
      if (rightEntry && rightEntry.type === "branch") {
        ev.preventDefault();
        if (!rightEntry.open) {
          keyboardNav = true;
          toggleBranch(rightEntry.branch.key);
        } else if (rightEntry.branch.children.length) {
          keyboardNav = true;
          moveSelection(selected + 1);
        }
      }
    } else if (ev.key === "ArrowLeft") {
      var leftEntry = entries[selected];
      if (leftEntry && leftEntry.type === "branch" && leftEntry.open) {
        ev.preventDefault();
        keyboardNav = true;
        toggleBranch(leftEntry.branch.key);
      } else if (leftEntry && leftEntry.branchKey) {
        // Naik ke baris cabang induknya.
        for (var bi = selected - 1; bi >= 0; bi--) {
          if (entries[bi].type === "branch" &&
              entries[bi].branch.key === leftEntry.branchKey) {
            ev.preventDefault();
            keyboardNav = true;
            moveSelection(bi);
            break;
          }
        }
      }
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      if (ev.repeat) return;
      var enterEntry = entries[selected];
      if (enterEntry && enterEntry.type === "loadmore") {
        loadMoreHistory();
      } else if (enterEntry && enterEntry.type === "branch") {
        keyboardNav = true;
        toggleBranch(enterEntry.branch.key);
      } else {
        pasteSelected();
      }
    } else if ((ev.ctrlKey || ev.metaKey) && (ev.key === "c" || ev.key === "C")) {
      if (ev.repeat) return;
      // Salin entri terpilih, kecuali pengguna sedang menyalin
      // teks pencarian yang ia tandai sendiri.
      var selText = qEl.value.substring(qEl.selectionStart || 0, qEl.selectionEnd || 0);
      if (!selText) {
        ev.preventDefault();
        copySelected();
      }
    } else if (/^[1-9]$/.test(ev.key) && (ev.altKey || qEl.value.trim() === "")) {
      if (ev.repeat) return;
      // Angka cepat sesuai badge: baris tempel terlihat ke-n.
      // Alt+angka selalu, angka polos saat pencarian kosong.
      var want = Number(ev.key);
      var seen = 0;
      for (var di = 0; di < entries.length; di++) {
        if (!isPasteable(entries[di])) continue;
        seen++;
        if (seen === want) {
          ev.preventDefault();
          keyboardNav = true;
          moveSelection(di);
          pasteSelected();
          break;
        }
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
        showMessage(window.BZ.friendlyError(e));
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

  // Pegangan tepi/sudut: seret ukuran jendela lewat Rust.
  // Saat pegangan ditekan, posisi mouse layar dan ukuran panel
  // saat itu dicatat sebagai acuan. Selama seretan yang dikirim
  // jarak total dari titik awal plus ukuran awal, jadi target
  // selalu dihitung dari acuan dan perintah yang terlambat atau
  // dobel tidak menumpuk jadi lonjakan. Ukuran hanya disimpan
  // bila resize terjadi sesudah pegangan benar-benar diseret,
  // supaya ukuran bawaan saat panel dibuka tidak menimpa yang
  // tersimpan.
  var resizeSaveUntil = 0;
  var sizeSaveTimer = null;
  var resizeDrag = null;
  Array.prototype.forEach.call(document.querySelectorAll(".rz"), function (handle) {
    handle.addEventListener("mousedown", function (ev) {
      ev.preventDefault();
      resizeSaveUntil = Date.now() + 2000;
      resizeDrag = {
        direction: handle.getAttribute("data-dir"),
        startX: ev.screenX,
        startY: ev.screenY,
        baseWidth: window.innerWidth,
        baseHeight: window.innerHeight,
      };
    });
  });
  window.addEventListener("mousemove", function (ev) {
    if (!resizeDrag) return;
    resizeSaveUntil = Date.now() + 2000;
    invoke("start_resize", {
      direction: resizeDrag.direction,
      dx: ev.screenX - resizeDrag.startX,
      dy: ev.screenY - resizeDrag.startY,
      baseWidth: resizeDrag.baseWidth,
      baseHeight: resizeDrag.baseHeight,
    }).catch(function () {});
  });
  window.addEventListener("mouseup", function () { resizeDrag = null; });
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
