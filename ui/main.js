// Jendela utama: halaman Templat, Riwayat, dan Pengaturan.
(function () {
  var invoke = window.BZ.invoke;
  var t = window.BZ.t;

  // --- Elemen halaman Templat ---
  var foldersEl = document.getElementById("folders");
  var itemsEl = document.getElementById("items");
  var searchEl = document.getElementById("search");
  var statusEl = document.getElementById("status");
  var titleEl = document.getElementById("editor-title");
  var nameEl = document.getElementById("f-name");
  var folderEl = document.getElementById("f-folder");
  var bodyEl = document.getElementById("f-body");
  var pinnedEl = document.getElementById("f-pinned");
  var saveBtn = document.getElementById("save");
  var copyBtn = document.getElementById("copy");
  var deleteBtn = document.getElementById("delete");
  var macroMenuEl = document.getElementById("macro-menu");
  var macroPreviewEl = document.getElementById("macro-preview");
  var macroWarningEl = document.getElementById("macro-warning");
  var deleteFolderBtn = document.getElementById("delete-folder");
  var folderSectionEl = document.getElementById("folder-section");
  var subHintEl = document.getElementById("sub-hint");
  var hintEl = document.getElementById("hint");

  // --- Elemen halaman Riwayat ---
  var histSearchEl = document.getElementById("hist-search");
  var histListEl = document.getElementById("hist-list");
  var histPauseBtn = document.getElementById("hist-pause");
  var histClearBtn = document.getElementById("hist-clear");
  var histPrevTitleEl = document.getElementById("hist-prev-title");
  var histPrevMetaEl = document.getElementById("hist-prev-meta");
  var histPrevBodyEl = document.getElementById("hist-prev-body");
  var histPinBtn = document.getElementById("hist-pin");
  var histCopyBtn = document.getElementById("hist-copy");
  var histDeleteBtn = document.getElementById("hist-delete");
  var histStatusEl = document.getElementById("hist-status");

  // --- Elemen halaman Pengaturan ---
  var hkPanelEl = document.getElementById("hk-panel");
  var hkLastEl = document.getElementById("hk-last");
  var hkResetBtn = document.getElementById("hk-reset");
  var hkStatusEl = document.getElementById("hk-status");
  var histEnabledEl = document.getElementById("hist-enabled");
  var languageEl = document.getElementById("language");
  var languageStatusEl = document.getElementById("language-status");
  var themeEl = document.getElementById("theme");
  var themeStatusEl = document.getElementById("theme-status");
  var orderEl = document.getElementById("template-order");
  var orderStatusEl = document.getElementById("order-status");
  var autostartEl = document.getElementById("autostart");
  var autostartStatusEl = document.getElementById("autostart-status");
  var appVersionEl = document.getElementById("app-version");
  var updateAutoEl = document.getElementById("update-auto");
  var checkUpdateBtn = document.getElementById("check-update");
  var openReleaseBtn = document.getElementById("open-release");
  var updateStatusEl = document.getElementById("update-status");
  var histPauseSettingsBtn = document.getElementById("hist-pause-settings");
  var histClearTopBtn = document.getElementById("hist-clear-top");
  var histClearSettingsBtn = document.getElementById("hist-clear-settings");
  var privacyNoticeEl = document.getElementById("privacy-notice");
  var editorDirtyEl = document.getElementById("editor-dirty");
  var histStateEl = document.getElementById("hist-state");
  var settingsStatusEl = document.getElementById("settings-status");
  var privacyStatusEl = document.getElementById("privacy-status");

  var folders = [];
  var items = [];
  // null = semua, 0 = tanpa folder, selain itu id folder.
  var activeFolder = null;
  var editingId = null;
  var editorSnapshot = window.BZ.editorSnapshot("", "", "", false);
  var confirmDelete = false;
  var confirmDeleteFolder = false;
  var debounce = null;

  var settings = null;
  var settingsLoaded = false;
  // Cabang tree yang tertutup, key -> true. Settingnya berbagi
  // dengan panel, jadi buka-tutupnya sama di dua tempat.
  var closedBranches = {};
  var loadedMainSize = null;
  var currentPage = "templates";
  var capturing = null; // "panel" | "last" | null

  var histEntries = [];
  var histHasMore = false;
  var histNextOffset = 0;
  var histLoadingMore = false;
  var selectedHistId = null;
  var histDebounce = null;
  var histLoadSeq = 0;
  var histPreviewKey = null;
  var histPreviewToken = 0;
  var histPreviewCache = {};
  var confirmClear = false;
  var confirmDeleteHist = false;
  var confirmTimers = {};

  // Pesan sukses bersifat sementara dan hilang sendiri; error
  // menetap di area status sampai konteks berikutnya menggantinya.
  var statusTimers = new WeakMap();
  function setStatusEl(el, text, isError) {
    clearTimeout(statusTimers.get(el));
    el.textContent = text || "";
    el.className = "status" + (isError ? " error" : "");
    if (text && !isError) {
      statusTimers.set(el, setTimeout(function () {
        if (el.textContent === text) el.textContent = "";
      }, 3000));
    }
  }
  // Umpan balik sukses dekat aksi: label tombol berubah sesaat.
  var flashTimers = new WeakMap();
  function flashButton(btn, doneKey, restoreKey) {
    clearTimeout(flashTimers.get(btn));
    btn.textContent = t(doneKey);
    flashTimers.set(btn, setTimeout(function () {
      btn.textContent = t(restoreKey);
    }, 2000));
  }
  function setStatus(text, isError) { setStatusEl(statusEl, text, isError); }
  function fail(e) { setStatus(window.BZ.friendlyError(e), true); }
  function histFail(e) { setStatusEl(histStatusEl, window.BZ.friendlyError(e), true); }
  function hkFail(e) { setStatusEl(hkStatusEl, window.BZ.friendlyError(e), true); }
  function settingsFail(e) { setStatusEl(settingsStatusEl, window.BZ.friendlyError(e), true); }

  // Konfirmasi dua klik tidak boleh tertinggal: reset sendiri
  // sesudah 5 detik, saat fokus meninggalkan tombol, atau saat
  // konteks berubah (halaman, pilihan, bahasa).
  function resetConfirm(name) {
    clearTimeout(confirmTimers[name]);
    if (name === "delete") {
      confirmDelete = false;
      deleteBtn.textContent = t("delete");
    } else if (name === "folder") {
      confirmDeleteFolder = false;
      deleteFolderBtn.textContent = t("deleteFolder");
    } else if (name === "hist") {
      confirmDeleteHist = false;
      histDeleteBtn.textContent = t("delete");
    } else if (name === "clear") {
      confirmClear = false;
      [histClearBtn, histClearTopBtn, histClearSettingsBtn].forEach(function (btn) {
        if (btn) btn.textContent = t("clearHistory");
      });
    }
  }
  function resetAllConfirms() {
    ["delete", "folder", "hist", "clear"].forEach(resetConfirm);
  }
  function armConfirm(name, btn, labelKey) {
    btn.textContent = t(labelKey);
    clearTimeout(confirmTimers[name]);
    confirmTimers[name] = setTimeout(function () {
      resetConfirm(name);
    }, 5000);
  }
  deleteBtn.addEventListener("blur", function () { resetConfirm("delete"); });
  deleteFolderBtn.addEventListener("blur", function () { resetConfirm("folder"); });
  histDeleteBtn.addEventListener("blur", function () { resetConfirm("hist"); });
  histClearBtn.addEventListener("blur", function () { resetConfirm("clear"); });

  /* ================= Halaman Templat (v0.1) ================= */

  function renderFolders() {
    foldersEl.innerHTML = "";
    var noFolder = items.filter(function (i) { return !i.folder_id; }).length;

    function addRow(label, value, count) {
      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "folder-row" + (activeFolder === value ? " sel" : "");
      var name = document.createElement("span");
      name.textContent = label;
      btn.appendChild(name);
      var cnt = document.createElement("span");
      cnt.className = "cnt";
      cnt.textContent = count === null ? "" : String(count);
      btn.appendChild(cnt);
      btn.addEventListener("click", function () {
        activeFolder = value;
        resetConfirm("folder");
        renderFolders();
        renderItems();
      });
      foldersEl.appendChild(btn);
    }

    addRow(t("allTemplates"), null, null);
    folders.forEach(function (f) { addRow(f.name, f.id, f.item_count); });
    addRow(t("noFolder"), 0, noFolder);

    // Pilihan folder di editor.
    var current = folderEl.value;
    folderEl.innerHTML = "";
    var none = document.createElement("option");
    none.value = "";
    none.textContent = t("noFolder");
    folderEl.appendChild(none);
    folders.forEach(function (f) {
      var opt = document.createElement("option");
      opt.value = String(f.id);
      opt.textContent = f.name;
      folderEl.appendChild(opt);
    });
    folderEl.value = current;
  }

  function visibleItems() {
    if (activeFolder === null) return items;
    if (activeFolder === 0) return items.filter(function (i) { return !i.folder_id; });
    return items.filter(function (i) { return i.folder_id === activeFolder; });
  }

  function itemRow(item, treeChild) {
    var btn = document.createElement("button");
    btn.type = "button";
    btn.className = "item-row" + (treeChild ? " tree-child" : "") +
      (item.id === editingId ? " sel" : "");

    var head = document.createElement("span");
    head.className = "t";
    if (treeChild) head.appendChild(window.BZ.icon("doc"));
    var name = document.createElement("span");
    name.className = "hist-name";
    name.textContent = item.name;
    head.appendChild(name);
    if (item.pinned) {
      var pin = document.createElement("span");
      pin.className = "pin";
      pin.textContent = t("pinnedTag");
      head.appendChild(pin);
    }
    btn.appendChild(head);

    var p = document.createElement("span");
    p.className = "p";
    p.textContent = item.body.replace(/\s+/g, " ");
    btn.appendChild(p);

    if (item.folder_name) {
      var m = document.createElement("span");
      m.className = "m";
      m.textContent = item.folder_name;
      btn.appendChild(m);
    }

    btn.addEventListener("click", function () { editItem(item); });
    return btn;
  }

  function toggleBranch(key) {
    if (closedBranches[key]) delete closedBranches[key];
    else closedBranches[key] = true;
    invoke("save_tree_closed", { keys: Object.keys(closedBranches) })
      .catch(function () {});
    renderItems();
  }

  function renderItems() {
    itemsEl.innerHTML = "";
    var rows = visibleItems();
    if (rows.length === 0 && searchEl.value.trim()) {
      var emptySearch = document.createElement("div");
      emptySearch.className = "list-empty";
      emptySearch.textContent = t("noTemplateMatch");
      itemsEl.appendChild(emptySearch);
      return;
    }

    // Mencari: daftar datar seperti sebelumnya. Tanpa pencarian:
    // tree folder yang bisa dibuka-tutup, mengikuti filter folder
    // di sidebar bila ada yang dipilih.
    if (searchEl.value.trim()) {
      rows.forEach(function (item) {
        itemsEl.appendChild(itemRow(item, false));
      });
      return;
    }

    var treeFolders = folders;
    if (activeFolder === 0) treeFolders = [];
    else if (activeFolder !== null) {
      treeFolders = folders.filter(function (f) { return f.id === activeFolder; });
    }
    var branches = window.BZ.buildTree(treeFolders, rows, null);
    if (branches.length === 0) {
      var empty = document.createElement("div");
      empty.className = "list-empty";
      empty.textContent = t("noTemplateHere");
      itemsEl.appendChild(empty);
      return;
    }
    window.BZ.visibleRows(branches, closedBranches).forEach(function (row) {
      if (row.type === "branch") {
        var branch = row.branch;
        var btn = document.createElement("button");
        btn.type = "button";
        btn.className = "tree-branch-row";
        var chev = window.BZ.icon("chevron");
        chev.className += " tree-chevron" + (row.open ? " open" : "");
        btn.appendChild(chev);
        btn.appendChild(window.BZ.icon("folder"));
        var name = document.createElement("span");
        name.className = "tree-branch-name";
        name.textContent = branch.label;
        btn.appendChild(name);
        var cnt = document.createElement("span");
        cnt.className = "cnt";
        cnt.textContent = branch.children.length + " " + t("templatesUnit");
        btn.appendChild(cnt);
        btn.addEventListener("click", function () { toggleBranch(branch.key); });
        itemsEl.appendChild(btn);
        if (row.open && branch.children.length === 0) {
          var note = document.createElement("div");
          note.className = "list-empty small tree-note";
          note.textContent = t("folderEmpty");
          itemsEl.appendChild(note);
        }
      } else {
        itemsEl.appendChild(itemRow(row.item, true));
      }
    });
  }

  function load() {
    return Promise.all([
      window.BZ.invokeRetry("list_folders"),
      window.BZ.invokeRetry("list_items", { query: searchEl.value.trim() || null }),
    ]).then(function (res) {
      folders = res[0];
      items = res[1];
      renderFolders();
      renderItems();
    }).catch(function () { setStatus(t("loadFailed"), true); });
  }

  function currentEditorSnapshot() {
    return window.BZ.editorSnapshot(nameEl.value, folderEl.value, bodyEl.value, pinnedEl.checked);
  }
  function editorDirty() {
    return window.BZ.isEditorDirty(editorSnapshot, nameEl.value, folderEl.value, bodyEl.value, pinnedEl.checked);
  }
  function updateDirtyUI() {
    editorDirtyEl.hidden = !editorDirty();
    editorDirtyEl.textContent = t("unsavedChanges");
  }
  function markEditorClean() {
    editorSnapshot = currentEditorSnapshot();
    updateDirtyUI();
  }
  function confirmDiscard() {
    return !editorDirty() || window.confirm(t("discardChanges"));
  }
  [nameEl, folderEl, bodyEl, pinnedEl].forEach(function (el) {
    el.addEventListener("input", updateDirtyUI);
    el.addEventListener("change", updateDirtyUI);
  });

  function editItem(item, force) {
    if (!force && !confirmDiscard()) return;
    editingId = item.id;
    resetConfirm("delete");
    titleEl.textContent = t("editTemplate");
    nameEl.value = item.name;
    bodyEl.value = item.body;
    pinnedEl.checked = !!item.pinned;
    folderEl.value = item.folder_id ? String(item.folder_id) : "";
    setStatus("");
    macroMenuEl.hidden = true;
    markEditorClean();
    updateMacroPreview();
    renderItems();
  }

  function newItem(force) {
    if (!force && !confirmDiscard()) return;
    editingId = null;
    resetConfirm("delete");
    titleEl.textContent = t("newTemplate");
    nameEl.value = "";
    bodyEl.value = "";
    pinnedEl.checked = false;
    folderEl.value = activeFolder && activeFolder !== 0 ? String(activeFolder) : "";
    setStatus("");
    macroMenuEl.hidden = true;
    markEditorClean();
    updateMacroPreview();
    renderItems();
    nameEl.focus();
  }

  document.getElementById("new-item").addEventListener("click", function () { newItem(false); });

  // ---------- makro di editor ----------

  function macroChoices() {
    return [
      [t("macroToday"), "%ExTime(#d #B #Y)%"],
      [t("macroDateTimeNow"), "%ExTime(#c)%"],
      [t("macroTimeNow"), "%ExTime(#H:#M)%"],
      [t("macroFullDayDate"), "%ExTime(#A, #d #B #Y)%"],
      [t("macroTomorrow"), "%ExTime(+1d;#d #B #Y)%"],
      [t("macroCustomDate"), "%ExTime(#Y-#m-#d)%"],
      [t("macroListChoice"), "%List(\n" + t("macroListSample1") + "\n" + t("macroListSample2") + "\n)%"],
      [t("macroRandomLine"), "%RandomFromList(\n" + t("macroRandomSample1") + "\n" + t("macroRandomSample2") + "\n" + t("macroRandomSample3") + "\n)%"],
      [t("macroRandomNumber"), "%RandomNumber(1,100)%"],
      [t("macroClipNow"), "%Clip()%"],
      [t("macroClipLatest"), "%Clip(1)%"],
      [t("macroPrint"), "%Print(" + t("macroPrintSample") + ")%"],
      [t("macroPressTab"), "%Control(TAB)%"],
      [t("macroPressEnter"), "%Control(ENTER)%"],
      [t("macroPauseHalf"), "%Control(@500)%"],
      [t("macroOpen"), "%Open(https://example.com)%"],
      [t("macroRemark"), "%Remark(" + t("macroRemarkSample") + ")%"],
    ];
  }

  function renderMacroMenu() {
    macroMenuEl.innerHTML = "";
    macroChoices().forEach(function (choice) {
      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "macro-menu-row";
      var label = document.createElement("span");
      label.textContent = choice[0];
      btn.appendChild(label);
      var syntax = document.createElement("code");
      syntax.textContent = choice[1].replace(/\n/g, " ");
      btn.appendChild(syntax);
      btn.addEventListener("click", function () {
        macroMenuEl.hidden = true;
        insertAtCursor(choice[1]);
      });
      macroMenuEl.appendChild(btn);
    });
  }

  function insertAtCursor(text) {
    var start = bodyEl.selectionStart || 0;
    var end = bodyEl.selectionEnd || 0;
    bodyEl.value = bodyEl.value.slice(0, start) + text + bodyEl.value.slice(end);
    var pos = start + text.length;
    bodyEl.focus();
    bodyEl.setSelectionRange(pos, pos);
    updateMacroPreview();
    updateDirtyUI();
  }

  renderMacroMenu();

  document.getElementById("insert-macro").addEventListener("click", function () {
    macroMenuEl.hidden = !macroMenuEl.hidden;
  });

  var macroPreviewTimer = null;
  var macroPreviewToken = 0;
  function updateMacroPreview() {
    clearTimeout(macroPreviewTimer);
    var token = ++macroPreviewToken;
    macroPreviewTimer = setTimeout(function () {
      invoke("preview_macro", { body: bodyEl.value })
        .then(function (data) {
          if (token !== macroPreviewToken) return;
          macroPreviewEl.textContent = data.text || t("empty");
          if (data.unknown && data.unknown.length) {
            macroWarningEl.hidden = false;
macroWarningEl.textContent = t("unknownMacroEditor", { names: data.unknown.join(", ") });
          } else {
            macroWarningEl.hidden = true;
            macroWarningEl.textContent = "";
          }
        })
        .catch(function () {
          if (token !== macroPreviewToken) return;
          macroPreviewEl.textContent = t("previewFailed");
          macroWarningEl.hidden = true;
          macroWarningEl.textContent = "";
        });
    }, 150);
  }

  bodyEl.addEventListener("input", updateMacroPreview);

  function saveEditor() {
    var invalid = window.BZ.validateTemplate(nameEl.value, bodyEl.value);
    if (invalid) {
      setStatus(t(invalid), true);
      (invalid === "bodyRequired" ? bodyEl : nameEl).focus();
      return;
    }
    invoke("save_item", {
      id: editingId,
      folderId: folderEl.value ? Number(folderEl.value) : null,
      name: nameEl.value.trim(),
      body: bodyEl.value,
      pinned: pinnedEl.checked,
    }).then(function (id) {
      editingId = id;
      nameEl.value = nameEl.value.trim();
      titleEl.textContent = t("editTemplate");
      markEditorClean();
      setStatus("");
      flashButton(saveBtn, "savedButton", "save");
      return load();
    }).catch(fail);
  }
  saveBtn.addEventListener("click", saveEditor);
  document.addEventListener("keydown", function (ev) {
    if ((ev.ctrlKey || ev.metaKey) && (ev.key === "s" || ev.key === "S")) {
      ev.preventDefault();
      if (currentPage === "templates") saveEditor();
    }
  });

  var copyBusy = false;
  copyBtn.addEventListener("click", function () {
    if (copyBusy) return;
    if (editorDirty()) {
      setStatus(t("saveFirstToCopy"), true);
      return;
    }
    if (!editingId) {
      setStatus(t("saveFirstToCopy"), true);
      return;
    }
    copyBusy = true;
    invoke("copy_item", { id: editingId, choices: [] })
      .then(function (step) {
        if (step && step.kind === "list") {
          invoke("cancel_macro").catch(function () {});
          setStatus(t("listCopyViaPanel"), true);
          return null;
        }
        setStatus("");
        flashButton(copyBtn, "copiedButton", "copyContent");
        return load();
      })
      .catch(fail)
      .then(function () { copyBusy = false; });
  });

  deleteBtn.addEventListener("click", function () {
    if (!editingId) {
      setStatus(t("noTemplateOpen"), true);
      return;
    }
    if (!confirmDelete) {
      confirmDelete = true;
      armConfirm("delete", deleteBtn, "confirmDelete");
      return;
    }
    invoke("delete_item", { id: editingId })
      .then(function () {
        newItem(true);
        setStatus(t("templateDeleted"));
        return load();
      })
      .catch(fail);
  });

  searchEl.addEventListener("input", function () {
    resetConfirm("delete");
    clearTimeout(debounce);
    debounce = setTimeout(load, 120);
  });

  document.getElementById("add-folder").addEventListener("click", function () {
    var input = document.getElementById("new-folder");
    invoke("save_folder", { id: null, name: input.value })
      .then(function () {
        input.value = "";
        setStatus(t("folderAdded"));
        return load();
      })
      .catch(fail);
  });

  document.getElementById("rename-folder").addEventListener("click", function () {
    if (!activeFolder) {
      setStatus(t("chooseFolderFirst"), true);
      return;
    }
    var input = document.getElementById("new-folder");
    if (!input.value.trim()) {
      setStatus(t("typeNewFolderName"), true);
      input.focus();
      return;
    }
    invoke("save_folder", { id: activeFolder, name: input.value })
      .then(function () {
        input.value = "";
        setStatus(t("folderRenamed"));
        return load();
      })
      .catch(fail);
  });

  deleteFolderBtn.addEventListener("click", function () {
    if (!activeFolder) {
      setStatus(t("chooseFolderFirst"), true);
      return;
    }
    if (!confirmDeleteFolder) {
      confirmDeleteFolder = true;
      armConfirm("folder", deleteFolderBtn, "confirmDeleteFolder");
      return;
    }
    invoke("delete_folder", { id: activeFolder })
      .then(function () {
        activeFolder = null;
        resetConfirm("folder");
        setStatus(t("folderDeleted"));
        return load();
      })
      .catch(fail);
  });

  /* ================= Navigasi halaman ================= */

  var navBtns = Array.prototype.slice.call(document.querySelectorAll(".nav-row"));
  var pages = {
    templates: document.getElementById("page-templates"),
    history: document.getElementById("page-history"),
    settings: document.getElementById("page-settings"),
  };

  function showPage(name) {
    resetAllConfirms();
    currentPage = name;
    navBtns.forEach(function (btn) {
      btn.className = "nav-row" + (btn.getAttribute("data-page") === name ? " sel" : "");
    });
    Object.keys(pages).forEach(function (key) {
      pages[key].hidden = key !== name;
    });
    // Folder hanya urusan halaman Templat.
    folderSectionEl.hidden = name !== "templates";
    if (name === "history") {
      loadHistory();
    } else if (name === "settings") {
      refreshSettings();
      // Keadaan mulai otomatis bisa berubah dari Pengaturan
      // Windows, jadi dibaca ulang tiap halaman ini dibuka.
      refreshAutostart();
    }
  }

  navBtns.forEach(function (btn) {
    btn.addEventListener("click", function () {
      showPage(btn.getAttribute("data-page"));
    });
  });

  /* ================= Setting bersama ================= */

  function hotkeyValue(which) {
    if (!settings) return which === "panel" ? "ctrl+u" : "ctrl+o";
    return which === "panel" ? settings.hotkey_panel : settings.hotkey_last;
  }

  function updateSidebarHints() {
    var panelLabel = window.BZ.formatHotkey(hotkeyValue("panel"));
    var lastLabel = window.BZ.formatHotkey(hotkeyValue("last"));
    subHintEl.textContent = t("subHint", { panel: panelLabel });
    hintEl.textContent = t("sidebarHint", { panel: panelLabel, last: lastLabel });
  }

  function updatePauseUI() {
    var enabled = !!(settings && settings.history_enabled);
    var paused = !!(settings && settings.history_paused);
    [histPauseBtn, histPauseSettingsBtn].forEach(function (btn) {
      if (settings && settings.history_privacy_notice_pending) {
        btn.textContent = t("historyWaiting");
        btn.disabled = true;
        btn.className = "paused";
        btn.title = t("recordingWaitingPrivacy");
      } else if (!enabled) {
        btn.textContent = t("historyOff");
        btn.disabled = true;
        btn.className = "";
        btn.title = t("historyOffTitleSettings");
      } else {
        btn.disabled = false;
        btn.textContent = paused ? t("resumeRecording") : t("pauseRecording");
        btn.className = paused ? "paused" : "";
        btn.title = paused
          ? t("pausedTitle")
          : t("pauseTitle");
      }
    });
    histStateEl.textContent = settings && settings.history_privacy_notice_pending
      ? t("recordingWaitingPrivacy")
      : !enabled
        ? t("recordingOff")
        : paused
          ? t("recordingPaused")
          : t("recordingRunning");
  }

  function applySettings(s) {
    settings = s;
    window.BZ.setLanguage(s && s.language);
    window.BZ.setTheme(s && s.theme);
    if (languageEl) languageEl.value = window.BZ.language();
    if (themeEl) themeEl.value = window.BZ.theme();
    if (orderEl) {
      orderEl.value = ["name", "last_used", "last_updated"].indexOf(s && s.template_order) >= 0
        ? s.template_order : "name";
    }
    renderFolders();
    renderMacroMenu();
    renderHistList();
    histPreviewKey = null;
    renderHistPreview();
    updateHistButtons();
    resetConfirm("delete");
    resetConfirm("folder");
    titleEl.textContent = editingId ? t("editTemplate") : t("newTemplate");
    settingsLoaded = true;
    closedBranches = {};
    (s.tree_closed || []).forEach(function (key) {
      closedBranches[key] = true;
    });
    renderItems();
    if (s.main_width && s.main_height) {
      loadedMainSize = { width: s.main_width, height: s.main_height };
    }
    if (capturing !== "panel") hkPanelEl.value = window.BZ.formatHotkey(s.hotkey_panel);
    if (capturing !== "last") hkLastEl.value = window.BZ.formatHotkey(s.hotkey_last);
    histEnabledEl.checked = !!s.history_enabled;
    privacyNoticeEl.hidden = !s.history_privacy_notice_pending;
    if (updateAutoEl) updateAutoEl.checked = s.update_check_enabled !== false;
    renderUpdate();
    updateSidebarHints();
    updatePauseUI();
  }

  function refreshSettings() {
    return window.BZ.invokeRetry("get_settings").then(applySettings).catch(function () {
      hkFail(t("settingsLoadFailed"));
      setStatusEl(settingsStatusEl, t("settingsLoadFailed"), true);
      setStatus(t("settingsLoadFailed"), true);
    });
  }

  var pauseBusy = false;
  function togglePause(reportError) {
    if (!settings || !settings.history_enabled || pauseBusy) return;
    pauseBusy = true;
    var next = !settings.history_paused;
    invoke("set_history_paused", { paused: next })
      .then(function () {
        settings.history_paused = next;
        updatePauseUI();
        setStatusEl(histStatusEl, next ? t("pausedStatus") : t("resumedStatus"));
        setStatusEl(settingsStatusEl, next ? t("pausedShort") : t("resumedStatus"));
      })
      .catch(reportError)
      .then(function () { pauseBusy = false; });
  }
  histPauseBtn.addEventListener("click", function () { togglePause(histFail); });
  histPauseSettingsBtn.addEventListener("click", function () { togglePause(settingsFail); });

  histEnabledEl.addEventListener("change", function () {
    var enabled = histEnabledEl.checked;
    invoke("set_history_enabled", { enabled: enabled })
      .then(function () {
        if (settings) settings.history_enabled = enabled;
        updatePauseUI();
        setStatusEl(settingsStatusEl, enabled
          ? t("historyEnabledStatus")
          : t("historyDisabledStatus"));
      })
      .catch(function (e) {
        histEnabledEl.checked = !!(settings && settings.history_enabled);
        settingsFail(e);
      });
  });

  [["privacy-keep", "keep"], ["privacy-pause", "pause"], ["privacy-off", "off"]].forEach(function (pair) {
    document.getElementById(pair[0]).addEventListener("click", function () {
      invoke("ack_history_privacy", { action: pair[1] })
        .then(applySettings)
        .catch(function (e) {
          if (privacyStatusEl) setStatusEl(privacyStatusEl, window.BZ.friendlyError(e), true);
          settingsFail(e);
        });
    });
  });

  if (languageEl) {
    languageEl.addEventListener("change", function () {
      invoke("set_language", { language: languageEl.value })
        .then(function (s) {
          applySettings(s);
          updateMacroPreview();
          setStatusEl(languageStatusEl, t("languageSaved"));
        })
        .catch(function (e) {
          languageEl.value = window.BZ.language();
          setStatusEl(languageStatusEl, window.BZ.friendlyError(e), true);
        });
    });
  }

  if (themeEl) {
    themeEl.addEventListener("change", function () {
      // Terapkan seketika supaya terasa langsung, lalu simpan.
      window.BZ.setTheme(themeEl.value);
      invoke("set_theme", { theme: themeEl.value })
        .then(function (s) {
          applySettings(s);
          setStatusEl(themeStatusEl, t("themeSaved"));
        })
        .catch(function (e) {
          themeEl.value = window.BZ.theme();
          setStatusEl(themeStatusEl, window.BZ.friendlyError(e), true);
        });
    });
  }

  if (orderEl) {
    orderEl.addEventListener("change", function () {
      invoke("set_template_order", { order: orderEl.value })
        .then(function (s) {
          applySettings(s);
          // Daftar dimuat ulang supaya urutan baru langsung terlihat.
          load();
          setStatusEl(orderStatusEl, t("orderSaved"));
        })
        .catch(function (e) {
          orderEl.value = (settings && settings.template_order) || "name";
          setStatusEl(orderStatusEl, window.BZ.friendlyError(e), true);
        });
    });
  }

  /* ================= Mulai otomatis ================= */

  // Keadaan sakelar selalu dari pendaftaran sebenarnya di Windows,
  // bukan tebakan antarmuka. null berarti belum berhasil dibaca.
  var autostartKnown = null;
  var autostartBusy = false;

  function renderAutostart() {
    if (!autostartEl) return;
    autostartEl.checked = autostartKnown === true;
    autostartEl.disabled = autostartBusy || autostartKnown === null;
  }

  function refreshAutostart() {
    if (!autostartEl || autostartBusy) return;
    window.BZ.invokeRetry("get_autostart_enabled")
      .then(function (enabled) {
        autostartKnown = !!enabled;
        renderAutostart();
      })
      .catch(function () {
        autostartKnown = null;
        renderAutostart();
        setStatusEl(autostartStatusEl, t("autostartLoadFailed"), true);
      });
  }

  if (autostartEl) {
    autostartEl.addEventListener("change", function () {
      if (autostartBusy || autostartKnown === null) {
        renderAutostart();
        return;
      }
      var desired = autostartEl.checked;
      autostartBusy = true;
      renderAutostart();
      invoke("set_autostart_enabled", { enabled: desired })
        .then(function (actual) {
          autostartKnown = !!actual;
          setStatusEl(autostartStatusEl,
            autostartKnown ? t("autostartOn") : t("autostartOff"));
        })
        .catch(function () {
          // Gagal: baca keadaan sebenarnya lagi, sakelar kembali
          // ke sana, pesannya manusiawi tanpa teks teknis.
          return window.BZ.invokeRetry("get_autostart_enabled")
            .then(function (enabled) { autostartKnown = !!enabled; })
            .catch(function () { autostartKnown = null; })
            .then(function () {
              setStatusEl(autostartStatusEl, t("autostartFailed"), true);
            });
        })
        .then(function () {
          autostartBusy = false;
          renderAutostart();
        });
    });
    refreshAutostart();
  }

  /* ================= Tentang dan cek update ================= */

  var appVersion = null;
  var updateChecking = false;
  var updateFailed = false;

  function renderUpdate() {
    if (appVersionEl) {
      appVersionEl.textContent = appVersion
        ? t("appVersion", { version: appVersion }) : "";
    }
    var available = !!(settings && settings.update_available);
    if (openReleaseBtn) openReleaseBtn.hidden = !available;
    if (checkUpdateBtn) checkUpdateBtn.disabled = updateChecking;
    if (!updateStatusEl) return;
    var text = "";
    var isError = false;
    if (updateChecking) {
      text = t("checkingUpdate");
    } else if (updateFailed) {
      text = t("updateCheckFailed");
      isError = true;
    } else if (available) {
      text = t("updateAvailable", {
        version: settings.update_latest_version || "",
      });
    } else if (settings && settings.update_last_checked_at) {
      text = t("updateUpToDate") + " " + t("updateLastChecked", {
        time: window.BZ.relTime(settings.update_last_checked_at),
      });
    }
    updateStatusEl.textContent = text;
    updateStatusEl.className = "status" + (isError ? " error" : "");
  }

  function checkUpdate() {
    if (updateChecking) return;
    updateChecking = true;
    updateFailed = false;
    renderUpdate();
    window.BZ.invokeRetry("check_update")
      .then(function (status) {
        if (settings && status) {
          settings.update_last_checked_at = status.checked_at;
          settings.update_latest_version = status.latest_version;
          settings.update_available = !!status.update_available;
        }
      })
      .catch(function () { updateFailed = true; })
      .then(function () {
        updateChecking = false;
        renderUpdate();
      });
  }

  if (checkUpdateBtn) checkUpdateBtn.addEventListener("click", checkUpdate);
  if (openReleaseBtn) {
    openReleaseBtn.addEventListener("click", function () {
      invoke("open_release_page").catch(function (e) {
        setStatusEl(updateStatusEl, window.BZ.friendlyError(e), true);
      });
    });
  }
  if (updateAutoEl) {
    updateAutoEl.addEventListener("change", function () {
      var enabled = updateAutoEl.checked;
      invoke("set_update_check_enabled", { enabled: enabled })
        .then(function (s) {
          var wasStale = !s.update_last_checked_at ||
            Math.floor(Date.now() / 1000) - s.update_last_checked_at >= 86400;
          applySettings(s);
          updateStatusEl.textContent =
            enabled ? t("updateAutoOn") : t("updateAutoOff");
          updateStatusEl.className = "status";
          setTimeout(renderUpdate, 3000);
          // Baru dinyalakan dan hasil terakhir sudah basi: cek
          // sekarang, itu tindakan eksplisit pengguna.
          if (enabled && wasStale) checkUpdate();
        })
        .catch(function (e) {
          updateAutoEl.checked = !settings || settings.update_check_enabled !== false;
          setStatusEl(updateStatusEl, window.BZ.friendlyError(e), true);
        });
    });
  }
  window.BZ.invokeRetry("get_app_info")
    .then(function (info) {
      appVersion = info && info.version;
      renderUpdate();
    })
    .catch(function () {});

  /* ================= Halaman Riwayat ================= */

  function selectedHist() {
    for (var i = 0; i < histEntries.length; i++) {
      if (histEntries[i].id === selectedHistId) return histEntries[i];
    }
    return null;
  }

  function updateHistButtons() {
    var entry = selectedHist();
    histPinBtn.disabled = !entry;
    histCopyBtn.disabled = !entry;
    histDeleteBtn.disabled = !entry;
    histPinBtn.textContent = entry && entry.pinned ? t("unpin") : t("pin");
    var hasUnpinned = histEntries.some(function (h) { return !h.pinned; });
    [histClearBtn, histClearTopBtn, histClearSettingsBtn].forEach(function (btn) {
      btn.disabled = !hasUnpinned;
      if (!confirmClear) btn.textContent = t("clearHistory");
    });
    if (!confirmDeleteHist) histDeleteBtn.textContent = t("delete");
    // Label tombol yang sedang berkedip sukses mengikuti bahasa baru
    // saat timernya selesai; tidak perlu diubah di sini.
  }

  function renderHistList() {
    histListEl.innerHTML = "";
    if (histEntries.length === 0) {
      var empty = document.createElement("div");
      empty.className = "list-empty";
      if (histSearchEl.value.trim()) {
        empty.textContent = t("noHistoryMatch");
      } else if (settings && !settings.history_enabled) {
        empty.textContent = t("historyOffSettings");
      } else if (settings && settings.history_paused) {
        empty.textContent = t("historyPausedEmptyMain");
      } else {
        empty.textContent = t("historyEmpty");
      }
      histListEl.appendChild(empty);
      return;
    }
    histEntries.forEach(function (hist) {
      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "item-row" + (hist.id === selectedHistId ? " sel" : "");

      var head = document.createElement("span");
      head.className = "t";
      var name = document.createElement("span");
      name.className = "hist-name";
      name.textContent = window.BZ.historyLabel(hist);
      head.appendChild(name);
      if (hist.pinned) {
        var pin = document.createElement("span");
        pin.className = "pin";
        pin.textContent = t("pinnedTag");
        head.appendChild(pin);
      }
      btn.appendChild(head);

      var m = document.createElement("span");
      m.className = "m";
      var parts = [window.BZ.relTime(hist.created_at)];
      if (hist.source_app) parts.push(hist.source_app);
      m.textContent = parts.join(" · ");
      btn.appendChild(m);

      btn.addEventListener("click", function () {
        if (selectedHistId !== hist.id) {
          selectedHistId = hist.id;
          resetConfirm("hist");
          resetConfirm("clear");
        }
        renderHistList();
        renderHistPreview();
        updateHistButtons();
      });
      histListEl.appendChild(btn);
    });
    if (histHasMore) {
      var more = document.createElement("button");
      more.type = "button";
      more.className = "item-row hist-loadmore";
      more.textContent = t("loadMore");
      more.addEventListener("click", loadMoreHistory);
      histListEl.appendChild(more);
    }
  }

  function renderHistPreview() {
    var hist = selectedHist();
    if (!hist) {
      histPreviewKey = null;
      histPreviewToken++; // batalkan pratinjau yang masih dalam perjalanan
      histPrevTitleEl.textContent = t("historyBranch");
      histPrevMetaEl.textContent = "";
      histPrevBodyEl.innerHTML = "";
      var note = document.createElement("div");
      note.className = "preview-note";
      note.textContent = histEntries.length
        ? t("pickHistoryEntry")
        : t("noHistoryEntry");
      histPrevBodyEl.appendChild(note);
      return;
    }
    var key = "history:" + hist.id;
    if (key === histPreviewKey) return;
    histPreviewKey = key;
    var token = ++histPreviewToken;

    histPrevTitleEl.textContent = window.BZ.historyLabel(hist);
    var parts = [];
    if (hist.source_app) parts.push(hist.source_app);
    parts.push(window.BZ.fullTime(hist.created_at));
    if (hist.kind === "image" && hist.width && hist.height) {
      parts.push(hist.width + "x" + hist.height);
    }
    if (hist.pinned) parts.push(t("pinnedTag"));
    histPrevMetaEl.textContent = parts.join(" · ");

    if (histPreviewCache[key]) {
      renderHistPreviewData(histPreviewCache[key]);
      return;
    }
    histPrevBodyEl.innerHTML = "";
    var loading = document.createElement("div");
    loading.className = "preview-note";
    loading.textContent = t("loadingPreview");
    histPrevBodyEl.appendChild(loading);

    invoke("get_history_preview", { id: hist.id })
      .then(function (data) {
        histPreviewCache[key] = data;
        if (token !== histPreviewToken) return;
        renderHistPreviewData(data);
      })
      .catch(function (e) {
        if (token !== histPreviewToken) return;
        histPrevBodyEl.innerHTML = "";
        var err = document.createElement("div");
        err.className = "preview-note";
        err.textContent = window.BZ.friendlyError(e);
        histPrevBodyEl.appendChild(err);
      });
  }

  function renderHistPreviewData(data) {
    histPrevBodyEl.innerHTML = "";
    if (data.kind === "image") {
      if (data.image_data_url) {
        var img = document.createElement("img");
        img.className = "preview-img";
        img.alt = t("imageAlt");
        img.src = data.image_data_url;
        histPrevBodyEl.appendChild(img);
      } else {
        var noimg = document.createElement("div");
        noimg.className = "preview-note";
        noimg.textContent = t("imageCannotShow");
        histPrevBodyEl.appendChild(noimg);
      }
      return;
    }
    var text = document.createElement("div");
    text.className = "preview-text";
    text.textContent = data.text || "";
    histPrevBodyEl.appendChild(text);
  }

  function loadHistory(preserveLoaded) {
    var seq = ++histLoadSeq;
    var loadedUnpinned = histEntries.filter(function (h) { return !h.pinned; }).length;
    var limit = preserveLoaded ? Math.max(20, loadedUnpinned) : 20;
    window.BZ.invokeRetry("list_history", {
      query: histSearchEl.value.trim() || null,
      limit: limit,
      offset: 0,
    })
      .then(function (page) {
        if (seq !== histLoadSeq) return;
        histEntries = (page && page.entries) || [];
        histHasMore = !!(page && page.has_more);
        histNextOffset = (page && page.next_offset) || 0;
        if (!selectedHist()) {
          selectedHistId = histEntries.length ? histEntries[0].id : null;
          histPreviewKey = null;
        }
        resetConfirm("clear");
        resetConfirm("hist");
        histPreviewCache = {};
        renderHistList();
        renderHistPreview();
        updateHistButtons();
      })
      .catch(function (e) {
        if (seq !== histLoadSeq) return;
        setStatusEl(histStatusEl, t("loadFailed"), true);
      });
  }

  function loadMoreHistory() {
    if (!histHasMore || histLoadingMore) return;
    histLoadingMore = true;
    var seq = histLoadSeq;
    invoke("list_history", {
      query: histSearchEl.value.trim() || null,
      limit: 20,
      offset: histNextOffset,
    }).then(function (page) {
      if (seq !== histLoadSeq) return;
      histEntries = histEntries.concat((page && page.entries) || []);
      histHasMore = !!(page && page.has_more);
      histNextOffset = (page && page.next_offset) || histNextOffset;
      renderHistList();
      updateHistButtons();
    }).catch(histFail).then(function () { histLoadingMore = false; });
  }

  histSearchEl.addEventListener("input", function () {
    resetConfirm("clear");
    resetConfirm("hist");
    updateHistButtons();
    clearTimeout(histDebounce);
    histDebounce = setTimeout(loadHistory, 120);
  });

  histPinBtn.addEventListener("click", function () {
    var hist = selectedHist();
    if (!hist) return;
    invoke("toggle_history_pin", { id: hist.id, pinned: !hist.pinned })
      .then(function () {
        setStatusEl(histStatusEl, hist.pinned ? t("unpinnedStatus") : t("pinnedStatus"));
        loadHistory(true);
      })
      .catch(histFail);
  });

  var histCopyBusy = false;
  histCopyBtn.addEventListener("click", function () {
    if (histCopyBusy) return;
    var hist = selectedHist();
    if (!hist) return;
    histCopyBusy = true;
    invoke("copy_history", { id: hist.id })
      .then(function () {
        setStatusEl(histStatusEl, t("historyCopied"));
      })
      .catch(histFail)
      .then(function () { histCopyBusy = false; });
  });

  histDeleteBtn.addEventListener("click", function () {
    var hist = selectedHist();
    if (!hist) return;
    if (!confirmDeleteHist) {
      confirmDeleteHist = true;
      armConfirm("hist", histDeleteBtn, "confirmDelete");
      return;
    }
    invoke("delete_history", { id: hist.id })
      .then(function () {
        selectedHistId = null;
        setStatusEl(histStatusEl, t("historyDeleted"));
        loadHistory(true);
      })
      .catch(histFail);
  });

  function clearHistoryClicked(btn) {
    if (!confirmClear) {
      confirmClear = true;
      armConfirm("clear", btn, "confirmClear");
      return;
    }
    var statusTarget = btn === histClearSettingsBtn ? settingsStatusEl : histStatusEl;
    invoke("clear_history")
      .then(function () {
        selectedHistId = null;
        setStatusEl(statusTarget, t("historyCleared"));
        loadHistory(true);
      })
      .catch(function (e) {
        setStatusEl(statusTarget, window.BZ.friendlyError(e), true);
      });
  }
  [histClearBtn, histClearTopBtn, histClearSettingsBtn].forEach(function (btn) {
    btn.addEventListener("click", function () { clearHistoryClicked(btn); });
    btn.addEventListener("blur", function () { resetConfirm("clear"); });
  });

  /* ================= Pengaturan hotkey ================= */

  var PUNCT_KEYS = {
    "-": "minus", "=": "equal", ",": "comma", ".": "period",
    "/": "slash", "\\": "backslash", ";": "semicolon", "'": "quote",
    "[": "bracketleft", "]": "bracketright", "`": "backquote",
  };
  var NAMED_KEYS = {
    ArrowUp: "arrowup", ArrowDown: "arrowdown",
    ArrowLeft: "arrowleft", ArrowRight: "arrowright",
    Enter: "enter", Tab: "tab", Escape: "escape",
    Home: "home", End: "end", PageUp: "pageup", PageDown: "pagedown",
    Insert: "insert", Delete: "delete", Backspace: "backspace",
  };

  function normalizeKey(ev) {
    var k = ev.key;
    if (k === " " || k === "Spacebar") return "space";
    if (k.length === 1) {
      var c = k.toLowerCase();
      if (/^[a-z0-9]$/.test(c)) return c;
      return PUNCT_KEYS[k] || null;
    }
    if (NAMED_KEYS[k]) return NAMED_KEYS[k];
    if (/^F([1-9]|1[0-2])$/.test(k)) return k.toLowerCase();
    return null;
  }

  function modifierParts(ev) {
    var parts = [];
    if (ev.ctrlKey) parts.push("ctrl");
    if (ev.altKey) parts.push("alt");
    if (ev.shiftKey) parts.push("shift");
    if (ev.metaKey) parts.push("super");
    return parts;
  }

  function bindHotkeyInput(which, input) {
    input.addEventListener("focus", function () {
      capturing = which;
      input.classList.add("capturing");
      input.value = t("pressCombination");
      setStatusEl(hkStatusEl, "");
    });
    input.addEventListener("blur", function () {
      if (capturing === which) capturing = null;
      input.classList.remove("capturing");
      // Kembalikan tampilan ke nilai aktif bila masih teks penangkap.
      // Label hasil dari Rust tidak ditimpa.
      if (input.value === t("pressCombination") || input.value === t("saving") || /\.\.\.$/.test(input.value)) {
        input.value = window.BZ.formatHotkey(hotkeyValue(which));
      }
    });
    input.addEventListener("keydown", function (ev) {
      var isModifierKey = ["Control", "Alt", "Shift", "Meta"].indexOf(ev.key) !== -1;
      if (isModifierKey) {
        ev.preventDefault();
        var mods = modifierParts(ev);
        input.value = mods.length
          ? window.BZ.formatHotkey(mods.join("+")) + "+..."
          : t("pressCombination");
        return;
      }
      var mods2 = modifierParts(ev);
      if (mods2.length === 0) {
        if (ev.key === "Tab") return; // biarkan fokus pindah
        ev.preventDefault();
        if (ev.key === "Escape") {
          input.blur();
          return;
        }
        setStatusEl(hkStatusEl,
          t("modifierRequired"), true);
        return;
      }
      ev.preventDefault();
      var key = normalizeKey(ev);
      if (!key) {
        setStatusEl(hkStatusEl,
          t("keyUnsupported"), true);
        return;
      }
      var value = mods2.concat([key]).join("+");
      if (value === hotkeyValue(which)) {
        input.value = window.BZ.formatHotkey(value);
        setStatusEl(hkStatusEl, t("hotkeyUnchanged"));
        input.blur();
        return;
      }
      input.value = t("saving");
      invoke("set_hotkey", { which: which, value: value })
        .then(function (label) {
          if (settings) {
            if (which === "panel") settings.hotkey_panel = value;
            else settings.hotkey_last = value;
          }
          input.value = label;
          updateSidebarHints();
          setStatusEl(hkStatusEl, t("hotkeyNow", {
            which: t(which === "panel" ? "hotkeyPanelName" : "hotkeyLastName"),
            label: label,
          }));
          input.blur();
        })
        .catch(function (e) {
          input.value = window.BZ.formatHotkey(hotkeyValue(which));
          hkFail(e);
          input.blur();
        });
    });
  }
  bindHotkeyInput("panel", hkPanelEl);
  bindHotkeyInput("last", hkLastEl);

  hkResetBtn.addEventListener("click", function () {
    invoke("reset_hotkeys")
      .then(function (s) {
        applySettings(s);
        setStatusEl(hkStatusEl, t("hotkeysReset"));
      })
      .catch(hkFail);
  });

  /* ================= Ukuran jendela utama ================= */

  var sizeSaveTimer = null;
  window.addEventListener("resize", function () {
    // Jangan simpan sebelum setting termuat, dan abaikan resize yang
    // ukurannya sama persis dengan setting termuat (ukuran bawaan saat
    // jendela dibuka tidak boleh menimpa yang tersimpan).
    if (!settingsLoaded) return;
    var width = window.innerWidth;
    var height = window.innerHeight;
    if (loadedMainSize &&
        width === loadedMainSize.width && height === loadedMainSize.height) {
      return;
    }
    clearTimeout(sizeSaveTimer);
    sizeSaveTimer = setTimeout(function () {
      var w = window.innerWidth;
      var h = window.innerHeight;
      invoke("save_window_size", { label: "main", width: w, height: h })
        .then(function () {
          loadedMainSize = { width: w, height: h };
        })
        .catch(function () {});
    }, 300);
  });

  /* ================= Mulai ================= */

  window.addEventListener("focus", function () {
    load();
    if (currentPage === "history") loadHistory(true);
    // Sinkronkan status jeda/hotkey yang mungkin berubah dari panel.
    window.BZ.invokeRetry("get_settings").then(applySettings).catch(function () {});
  });
  load();
  refreshSettings();
  updateMacroPreview();
})();
