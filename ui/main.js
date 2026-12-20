// Jendela utama: kelola folder dan templat.
(function () {
  var invoke = window.BZ.invoke;

  var foldersEl = document.getElementById("folders");
  var itemsEl = document.getElementById("items");
  var searchEl = document.getElementById("search");
  var statusEl = document.getElementById("status");
  var titleEl = document.getElementById("editor-title");
  var nameEl = document.getElementById("f-name");
  var folderEl = document.getElementById("f-folder");
  var bodyEl = document.getElementById("f-body");
  var pinnedEl = document.getElementById("f-pinned");
  var deleteBtn = document.getElementById("delete");
  var deleteFolderBtn = document.getElementById("delete-folder");

  var folders = [];
  var items = [];
  // null = semua, 0 = tanpa folder, selain itu id folder.
  var activeFolder = null;
  var editingId = null;
  var confirmDelete = false;
  var confirmDeleteFolder = false;
  var debounce = null;

  function setStatus(text, isError) {
    statusEl.textContent = text || "";
    statusEl.className = "status" + (isError ? " error" : "");
  }

  function fail(e) {
    setStatus(String(e), true);
  }

  function renderFolders() {
    foldersEl.innerHTML = "";
    var total = folders.reduce(function (n, f) { return n + f.item_count; }, 0);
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
        confirmDeleteFolder = false;
        deleteFolderBtn.textContent = "Hapus folder";
        renderFolders();
        renderItems();
      });
      foldersEl.appendChild(btn);
    }

    addRow("Semua templat", null, null);
    folders.forEach(function (f) { addRow(f.name, f.id, f.item_count); });
    addRow("Tanpa folder", 0, noFolder);
    void total;

    // Pilihan folder di editor.
    var current = folderEl.value;
    folderEl.innerHTML = "";
    var none = document.createElement("option");
    none.value = "";
    none.textContent = "Tanpa folder";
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

  function renderItems() {
    itemsEl.innerHTML = "";
    var rows = visibleItems();
    if (rows.length === 0) {
      var empty = document.createElement("div");
      empty.className = "list-empty";
      empty.textContent = searchEl.value.trim()
        ? "Tidak ada templat yang cocok dengan pencarian."
        : "Belum ada templat di sini. Buat lewat tombol Templat baru.";
      itemsEl.appendChild(empty);
      return;
    }
    rows.forEach(function (item) {
      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "item-row" + (item.id === editingId ? " sel" : "");

      var t = document.createElement("span");
      t.className = "t";
      var name = document.createElement("span");
      name.textContent = item.name;
      t.appendChild(name);
      if (item.pinned) {
        var pin = document.createElement("span");
        pin.className = "pin";
        pin.textContent = "disematkan";
        t.appendChild(pin);
      }
      btn.appendChild(t);

      var p = document.createElement("span");
      p.className = "p";
      p.textContent = item.body.replace(/\s+/g, " ");
      btn.appendChild(p);

      var m = document.createElement("span");
      m.className = "m";
      var parts = [];
      if (item.folder_name) parts.push(item.folder_name);
      parts.push(item.use_count > 0 ? "dipakai " + item.use_count + "x" : "belum dipakai");
      m.textContent = parts.join(" · ");
      btn.appendChild(m);

      btn.addEventListener("click", function () { editItem(item); });
      itemsEl.appendChild(btn);
    });
  }

  function load() {
    return Promise.all([
      invoke("list_folders"),
      invoke("list_items", { query: searchEl.value.trim() || null }),
    ]).then(function (res) {
      folders = res[0];
      items = res[1];
      renderFolders();
      renderItems();
    }).catch(fail);
  }

  function editItem(item) {
    editingId = item.id;
    confirmDelete = false;
    deleteBtn.textContent = "Hapus";
    titleEl.textContent = "Ubah templat";
    nameEl.value = item.name;
    bodyEl.value = item.body;
    pinnedEl.checked = !!item.pinned;
    folderEl.value = item.folder_id ? String(item.folder_id) : "";
    setStatus("");
    renderItems();
  }

  function newItem() {
    editingId = null;
    confirmDelete = false;
    deleteBtn.textContent = "Hapus";
    titleEl.textContent = "Templat baru";
    nameEl.value = "";
    bodyEl.value = "";
    pinnedEl.checked = false;
    folderEl.value = activeFolder && activeFolder !== 0 ? String(activeFolder) : "";
    setStatus("");
    renderItems();
    nameEl.focus();
  }

  document.getElementById("new-item").addEventListener("click", newItem);

  document.getElementById("save").addEventListener("click", function () {
    invoke("save_item", {
      id: editingId,
      folderId: folderEl.value ? Number(folderEl.value) : null,
      name: nameEl.value,
      body: bodyEl.value,
      pinned: pinnedEl.checked,
    }).then(function (id) {
      editingId = id;
      titleEl.textContent = "Ubah templat";
      setStatus("Tersimpan.");
      return load();
    }).catch(fail);
  });

  document.getElementById("copy").addEventListener("click", function () {
    if (!editingId) {
      setStatus("Simpan dulu, baru isi bisa disalin.", true);
      return;
    }
    invoke("copy_item", { id: editingId })
      .then(function () {
        setStatus("Isi templat disalin ke clipboard.");
        return load();
      })
      .catch(fail);
  });

  deleteBtn.addEventListener("click", function () {
    if (!editingId) {
      setStatus("Tidak ada templat yang sedang dibuka.", true);
      return;
    }
    if (!confirmDelete) {
      confirmDelete = true;
      deleteBtn.textContent = "Yakin hapus?";
      return;
    }
    invoke("delete_item", { id: editingId })
      .then(function () {
        newItem();
        setStatus("Templat dihapus.");
        return load();
      })
      .catch(fail);
  });

  searchEl.addEventListener("input", function () {
    clearTimeout(debounce);
    debounce = setTimeout(load, 120);
  });

  document.getElementById("add-folder").addEventListener("click", function () {
    var input = document.getElementById("new-folder");
    invoke("save_folder", { id: null, name: input.value })
      .then(function () {
        input.value = "";
        setStatus("Folder ditambahkan.");
        return load();
      })
      .catch(fail);
  });

  document.getElementById("rename-folder").addEventListener("click", function () {
    if (!activeFolder) {
      setStatus("Pilih folder dulu di daftar kiri.", true);
      return;
    }
    var input = document.getElementById("new-folder");
    if (!input.value.trim()) {
      setStatus("Ketik nama baru di kotak Folder baru, lalu tekan Ganti nama.", true);
      input.focus();
      return;
    }
    invoke("save_folder", { id: activeFolder, name: input.value })
      .then(function () {
        input.value = "";
        setStatus("Nama folder diganti.");
        return load();
      })
      .catch(fail);
  });

  deleteFolderBtn.addEventListener("click", function () {
    if (!activeFolder) {
      setStatus("Pilih folder dulu di daftar kiri.", true);
      return;
    }
    if (!confirmDeleteFolder) {
      confirmDeleteFolder = true;
      deleteFolderBtn.textContent = "Yakin? Templat pindah ke Tanpa folder";
      return;
    }
    invoke("delete_folder", { id: activeFolder })
      .then(function () {
        activeFolder = null;
        confirmDeleteFolder = false;
        deleteFolderBtn.textContent = "Hapus folder";
        setStatus("Folder dihapus. Templatnya pindah ke Tanpa folder.");
        return load();
      })
      .catch(fail);
  });

  window.addEventListener("focus", load);
  load();
})();
