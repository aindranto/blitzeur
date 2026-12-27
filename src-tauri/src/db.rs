//! Database Blitzeur: SQLite (WAL) + FTS5.
//!
//! Skema disederhanakan dari rancangan: folder, item, meta, setting.
//! Kolom kind/body_format/abbreviation/hotkey disiapkan untuk fase
//! berikutnya, tapi v0.1 hanya memakai item teks biasa. v0.2 menambah
//! tabel history (riwayat clipboard teks dan gambar) secara aditif.
//! v0.7 menghapus hitungan pemakaian templat: kolom lama dibersihkan
//! lewat migrasi, schema_version naik ke 3, data templat utuh.
//!
//! FTS5 memakai tabel external content dengan trigger sinkron. Kalau
//! pembuatan tabel FTS5 gagal (SQLite tanpa FTS5), pencarian jatuh ke
//! LIKE supaya aplikasi tetap jalan; rusqlite "bundled" normalnya
//! sudah mengaktifkan FTS5.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::i18n::tr;

pub struct Db {
    pub conn: Connection,
    pub fts: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub position: i64,
    pub item_count: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct Item {
    pub id: i64,
    pub folder_id: Option<i64>,
    pub folder_name: Option<String>,
    pub name: String,
    pub body: String,
    pub pinned: bool,
    pub last_used_at: Option<i64>,
}

/// Urutan templat di dalam cabang dan hasil pencarian. Cabang
/// Disematkan selalu di atas; mode ini mengurutkan isi tiap cabang.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateOrder {
    Name,
    LastUsed,
    LastUpdated,
}

impl TemplateOrder {
    /// Nilai setting yang sah; nilai lain atau kosong jadi nama A-Z,
    /// bawaan sejak hitungan pemakaian dihapus.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("last_used") => TemplateOrder::LastUsed,
            Some("last_updated") => TemplateOrder::LastUpdated,
            _ => TemplateOrder::Name,
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            TemplateOrder::Name => "name",
            TemplateOrder::LastUsed => "last_used",
            TemplateOrder::LastUpdated => "last_updated",
        }
    }

    fn order_by(self) -> &'static str {
        match self {
            TemplateOrder::Name => {
                "ORDER BY i.pinned DESC, i.name COLLATE NOCASE ASC, i.id ASC"
            }
            // Yang belum pernah dipakai (last_used_at kosong) di
            // bawah, urut nama di antara sesamanya.
            TemplateOrder::LastUsed => {
                "ORDER BY i.pinned DESC, (i.last_used_at IS NULL) ASC, \
                 i.last_used_at DESC, i.name COLLATE NOCASE ASC, i.id ASC"
            }
            TemplateOrder::LastUpdated => {
                "ORDER BY i.pinned DESC, i.updated_at DESC, \
                 i.name COLLATE NOCASE ASC, i.id ASC"
            }
        }
    }
}

pub fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Buka (atau buat) database di `path`. Mengembalikan Db dan penanda
/// apakah ini jalan pertama (seed baru saja ditanam).
pub fn open(path: &Path) -> Result<(Db, bool), String> {
    let conn = Connection::open(path).map_err(|e| e.to_string())?;
    let (fts, first_run) = init(&conn)?;
    Ok((Db { conn, fts }, first_run))
}

/// Siapkan skema di koneksi yang sudah terbuka. Dipakai juga oleh tes
/// dengan database in-memory. Idempoten: aman dipanggil berulang.
pub fn init(conn: &Connection) -> Result<(bool, bool), String> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA secure_delete = ON;
         PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS meta (
           key TEXT PRIMARY KEY,
           value TEXT
         );
         CREATE TABLE IF NOT EXISTS folder (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           parent_id INTEGER REFERENCES folder(id) ON DELETE SET NULL,
           name TEXT NOT NULL,
           position INTEGER NOT NULL DEFAULT 0,
           created_at INTEGER NOT NULL,
           updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS item (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           folder_id INTEGER REFERENCES folder(id) ON DELETE SET NULL,
           name TEXT NOT NULL,
           kind TEXT NOT NULL DEFAULT 'text' CHECK (kind IN ('text','rich','clip','file')),
           body TEXT NOT NULL DEFAULT '',
           body_format TEXT NOT NULL DEFAULT 'plain' CHECK (body_format IN ('plain','rtf')),
           abbreviation TEXT UNIQUE,
           hotkey TEXT,
           pinned INTEGER NOT NULL DEFAULT 0,
           last_used_at INTEGER,
           created_at INTEGER NOT NULL,
           updated_at INTEGER NOT NULL,
           deleted_at INTEGER
         );
         CREATE INDEX IF NOT EXISTS idx_item_folder ON item(folder_id, name);
         CREATE INDEX IF NOT EXISTS idx_item_last_used
           ON item(pinned DESC, last_used_at DESC);
         CREATE INDEX IF NOT EXISTS idx_item_updated
           ON item(pinned DESC, updated_at DESC);
         CREATE TABLE IF NOT EXISTS setting (
           key TEXT PRIMARY KEY,
           value TEXT
         );
         CREATE TABLE IF NOT EXISTS history (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           kind TEXT NOT NULL CHECK (kind IN ('text','image')),
           body TEXT,
           image BLOB,
           content_hash TEXT NOT NULL,
           source_app TEXT,
           width INTEGER,
           height INTEGER,
           pinned INTEGER NOT NULL DEFAULT 0,
           created_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_history_kind_created
           ON history(kind, created_at DESC, id DESC);
         CREATE INDEX IF NOT EXISTS idx_history_pinned_created
           ON history(pinned DESC, created_at DESC, id DESC);
         INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_version', '3');
         UPDATE meta SET value = '3'
           WHERE key = 'schema_version' AND CAST(value AS INTEGER) < 3;",
    )
    .map_err(|e| e.to_string())?;

    migrate_drop_use_count(conn)?;
    let fts = init_fts(conn);
    let first_run = seed_if_needed(conn)?;
    init_history_privacy(conn, first_run)?;
    Ok((fts, first_run))
}

/// Migrasi v0.7: hapus kolom hitungan pemakaian dari database lama.
/// Idempoten: database baru tidak punya kolomnya dan langkah ini
/// tidak melakukan apa-apa selain membuang index lama. Index lama
/// harus dibuang dulu, karena SQLite menolak menghapus kolom yang
/// masih dipakai index. DROP COLUMN butuh SQLite 3.35 ke atas;
/// SQLite terbundel jauh lebih baru. Di SQLite yang lebih tua
/// kolomnya dibiarkan, tidak lagi dibaca atau ditulis, supaya
/// aplikasi tetap jalan dan data templat utuh.
fn migrate_drop_use_count(conn: &Connection) -> Result<(), String> {
    conn.execute("DROP INDEX IF EXISTS idx_item_used", [])
        .map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("PRAGMA table_info(item)")
        .map_err(|e| e.to_string())?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| e.to_string())?;
    let mut has_column = false;
    for column in columns {
        if column.map_err(|e| e.to_string())? == "use_count" {
            has_column = true;
        }
    }
    if !has_column {
        return Ok(());
    }
    let version: String = conn
        .query_row("SELECT sqlite_version()", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    let mut parts = version.split('.').map(|part| part.parse::<i64>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    if major > 3 || (major == 3 && minor >= 35) {
        conn.execute("ALTER TABLE item DROP COLUMN use_count", [])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn init_fts(conn: &Connection) -> bool {
    let created = conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS item_fts USING fts5(
           name, body, content='item', content_rowid='id', tokenize='unicode61'
         );
         CREATE TRIGGER IF NOT EXISTS item_fts_ai AFTER INSERT ON item BEGIN
           INSERT INTO item_fts(rowid, name, body) VALUES (new.id, new.name, new.body);
         END;
         CREATE TRIGGER IF NOT EXISTS item_fts_ad AFTER DELETE ON item BEGIN
           INSERT INTO item_fts(item_fts, rowid, name, body)
             VALUES ('delete', old.id, old.name, old.body);
         END;
         CREATE TRIGGER IF NOT EXISTS item_fts_au AFTER UPDATE ON item BEGIN
           INSERT INTO item_fts(item_fts, rowid, name, body)
             VALUES ('delete', old.id, old.name, old.body);
           INSERT INTO item_fts(rowid, name, body) VALUES (new.id, new.name, new.body);
         END;",
    );
    if created.is_err() {
        return false;
    }
    // Samakan isi FTS dengan tabel item. Murah untuk ukuran data ini,
    // dan menutup celah kalau tabel FTS baru dibuat di database lama.
    conn.execute("INSERT INTO item_fts(item_fts) VALUES ('rebuild')", [])
        .is_ok()
}

/// Tanam data contoh sintetis hanya sekali, saat database masih kosong.
/// Penanda di meta membuat seed tidak muncul lagi walau semua data
/// contoh dihapus pengguna.
fn seed_if_needed(conn: &Connection) -> Result<bool, String> {
    let seeded: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'seeded'", [], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if seeded.is_some() {
        return Ok(false);
    }
    let existing: i64 = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM folder) + (SELECT COUNT(*) FROM item)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if existing > 0 {
        conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('seeded', '1')",
            [],
        )
        .map_err(|e| e.to_string())?;
        return Ok(false);
    }

    let now = now_epoch();
    let seed: &[(&str, &[(&str, &str, bool)])] = &[
        (
            "Surel",
            &[
                (
                    "Contoh: salam pembuka",
                    "Selamat pagi, terima kasih atas pesannya. Saya cek dulu, lalu saya kabari lagi.",
                    true,
                ),
                (
                    "Contoh: balasan terima kasih",
                    "Terima kasih banyak atas bantuannya. Sangat membantu.",
                    false,
                ),
                (
                    "Contoh: mohon maaf terlambat",
                    "Mohon maaf atas keterlambatan balasannya. Berikut saya sampaikan informasinya.",
                    false,
                ),
            ],
        ),
        (
            "Kerja",
            &[
                (
                    "Contoh: laporan harian",
                    "Laporan hari ini: pekerjaan selesai sesuai rencana, tidak ada kendala berarti.",
                    false,
                ),
                (
                    "Contoh: konfirmasi jadwal",
                    "Baik, jadwal tersebut saya konfirmasi. Sampai bertemu pada waktunya.",
                    false,
                ),
            ],
        ),
        (
            "Pribadi",
            &[(
                "Contoh: alamat pengiriman",
                "Jalan Contoh No. 1, Kota Contoh, 10000",
                false,
            )],
        ),
    ];

    for (pos, (folder_name, items)) in seed.iter().enumerate() {
        let folder_name = *folder_name;
        let items = *items;
        conn.execute(
            "INSERT INTO folder(name, position, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![folder_name, pos as i64, now],
        )
        .map_err(|e| e.to_string())?;
        let folder_id = conn.last_insert_rowid();
        for &(name, body, pinned) in items {
            conn.execute(
                "INSERT INTO item(folder_id, name, body, pinned, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![folder_id, name, body, pinned as i64, now],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES ('seeded', '1')",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(true)
}

const ITEM_COLS: &str = "i.id, i.folder_id, f.name, i.name, i.body, i.pinned, i.last_used_at";

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        folder_name: row.get(2)?,
        name: row.get(3)?,
        body: row.get(4)?,
        pinned: row.get::<_, i64>(5)? != 0,
        last_used_at: row.get(6)?,
    })
}

/// Ubah teks pencarian bebas menjadi query FTS5 yang aman: setiap kata
/// menjadi frasa prefix, digabung AND. Mengembalikan None kalau tidak
/// ada kata yang bisa dicari.
pub fn fts_query(raw: &str) -> Option<String> {
    let parts: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"*", s.replace('"', "")))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" AND "))
    }
}

pub fn list_items(
    db: &Db,
    query: Option<&str>,
    order: TemplateOrder,
) -> Result<Vec<Item>, String> {
    let item_order = order.order_by();
    let q = query.map(str::trim).filter(|s| !s.is_empty());
    let mut items = Vec::new();
    if let Some(raw) = q {
        if db.fts {
            if let Some(match_q) = fts_query(raw) {
                let sql = format!(
                    "SELECT {ITEM_COLS} FROM item_fts
                     JOIN item i ON i.id = item_fts.rowid
                     LEFT JOIN folder f ON f.id = i.folder_id
                     WHERE item_fts MATCH ?1 AND i.deleted_at IS NULL
                     {item_order} LIMIT 200"
                );
                let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![match_q], row_to_item)
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    items.push(row.map_err(|e| e.to_string())?);
                }
                return Ok(items);
            }
        }
        // Jalur LIKE: FTS5 tidak tersedia, atau query tanpa kata.
        let like = format!("%{}%", raw.replace('%', "").replace('_', ""));
        let sql = format!(
            "SELECT {ITEM_COLS} FROM item i
             LEFT JOIN folder f ON f.id = i.folder_id
             WHERE i.deleted_at IS NULL AND (i.name LIKE ?1 OR i.body LIKE ?1)
             {item_order} LIMIT 200"
        );
        let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![like], row_to_item)
            .map_err(|e| e.to_string())?;
        for row in rows {
            items.push(row.map_err(|e| e.to_string())?);
        }
        return Ok(items);
    }

    let sql = format!(
        "SELECT {ITEM_COLS} FROM item i
         LEFT JOIN folder f ON f.id = i.folder_id
         WHERE i.deleted_at IS NULL
         {item_order} LIMIT 500"
    );
    let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_item)
        .map_err(|e| e.to_string())?;
    for row in rows {
        items.push(row.map_err(|e| e.to_string())?);
    }
    Ok(items)
}

pub fn list_folders(db: &Db) -> Result<Vec<Folder>, String> {
    let mut stmt = db
        .conn
        .prepare(
            "SELECT f.id, f.name, f.position,
                    (SELECT COUNT(*) FROM item i
                      WHERE i.folder_id = f.id AND i.deleted_at IS NULL)
             FROM folder f ORDER BY f.position ASC, f.name COLLATE NOCASE ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Folder {
                id: row.get(0)?,
                name: row.get(1)?,
                position: row.get(2)?,
                item_count: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn save_item(
    db: &Db,
    id: Option<i64>,
    folder_id: Option<i64>,
    name: &str,
    body: &str,
    pinned: bool,
) -> Result<i64, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr("Nama templat tidak boleh kosong.", "Template name must not be empty.").to_string());
    }
    if body.trim().is_empty() {
        return Err(tr("Isi templat tidak boleh kosong.", "Template content must not be empty.").to_string());
    }
    let now = now_epoch();
    match id {
        Some(id) => {
            let changed = db
                .conn
                .execute(
                    "UPDATE item SET folder_id = ?1, name = ?2, body = ?3, pinned = ?4,
                     updated_at = ?5 WHERE id = ?6 AND deleted_at IS NULL",
                    params![folder_id, name, body, pinned as i64, now, id],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err(tr("Templat tidak ditemukan.", "Template not found.").to_string());
            }
            Ok(id)
        }
        None => {
            db.conn
                .execute(
                    "INSERT INTO item(folder_id, name, body, pinned, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                    params![folder_id, name, body, pinned as i64, now],
                )
                .map_err(|e| e.to_string())?;
            Ok(db.conn.last_insert_rowid())
        }
    }
}

/// Hapus lunak: baris ditandai deleted_at dan isi dikosongkan
/// supaya teks templat tidak tertinggal di database/FTS.
pub fn delete_item(db: &Db, id: i64) -> Result<(), String> {
    db.conn
        .execute(
            "UPDATE item SET deleted_at = ?1, name = '', body = '', abbreviation = NULL, hotkey = NULL WHERE id = ?2 AND deleted_at IS NULL",
            params![now_epoch(), id],
        )
        .map_err(|e| e.to_string())?;
    purge_deleted_bytes(db)
}

/// Bersihkan byte lama sesudah penghapusan: secure_delete menimpa
/// halaman bebas, checkpoint TRUNCATE mengosongkan WAL, VACUUM
/// membangun ulang berkas. Galat diteruskan, tidak ditelan.
fn wal_checkpoint_truncate(db: &Db) -> Result<(), String> {
    let (busy, _, _): (i64, i64, i64) = db
        .conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(|e| e.to_string())?;
    if busy != 0 {
        return Err(tr(
            "Data lokal sedang dipakai, pembersihan belum tuntas. Coba lagi sebentar.",
            "Local data is in use, cleanup did not finish. Try again in a moment.",
        )
        .to_string());
    }
    Ok(())
}

pub fn purge_deleted_bytes(db: &Db) -> Result<(), String> {
    db.conn.execute_batch("PRAGMA secure_delete = ON;").map_err(|e| e.to_string())?;
    wal_checkpoint_truncate(db)?;
    db.conn.execute_batch("VACUUM;").map_err(|e| e.to_string())?;
    wal_checkpoint_truncate(db)
}

pub fn save_folder(db: &Db, id: Option<i64>, name: &str) -> Result<i64, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr("Nama folder tidak boleh kosong.", "Folder name must not be empty.").to_string());
    }
    let now = now_epoch();
    match id {
        Some(id) => {
            let changed = db
                .conn
                .execute(
                    "UPDATE folder SET name = ?1, updated_at = ?2 WHERE id = ?3",
                    params![name, now, id],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err(tr("Folder tidak ditemukan.", "Folder not found.").to_string());
            }
            Ok(id)
        }
        None => {
            let next_pos: i64 = db
                .conn
                .query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM folder", [], |r| {
                    r.get(0)
                })
                .map_err(|e| e.to_string())?;
            db.conn
                .execute(
                    "INSERT INTO folder(name, position, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?3)",
                    params![name, next_pos, now],
                )
                .map_err(|e| e.to_string())?;
            Ok(db.conn.last_insert_rowid())
        }
    }
}

/// Hapus folder tidak menghapus templatnya: item pindah ke tanpa folder.
pub fn delete_folder(db: &Db, id: i64) -> Result<(), String> {
    db.conn
        .execute(
            "UPDATE item SET folder_id = NULL, updated_at = ?1 WHERE folder_id = ?2",
            params![now_epoch(), id],
        )
        .map_err(|e| e.to_string())?;
    db.conn
        .execute("DELETE FROM folder WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_item(db: &Db, id: i64) -> Result<Option<Item>, String> {
    let sql = format!(
        "SELECT {ITEM_COLS} FROM item i
         LEFT JOIN folder f ON f.id = i.folder_id
         WHERE i.id = ?1 AND i.deleted_at IS NULL"
    );
    db.conn
        .query_row(&sql, params![id], row_to_item)
        .optional()
        .map_err(|e| e.to_string())
}

/// Catat waktu terakhir dipakai. Hitungan pemakaian tidak lagi
/// dicatat; waktu ini jadi pilihan urutan dan penanda item
/// terakhir untuk Ctrl+O.
pub fn mark_used(db: &Db, id: i64) -> Result<(), String> {
    db.conn
        .execute(
            "UPDATE item SET last_used_at = ?1 WHERE id = ?2",
            params![now_epoch(), id],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Item terakhir yang ditempel/disalin, untuk Ctrl+O.
pub fn last_used_item(db: &Db) -> Result<Option<Item>, String> {
    let sql = format!(
        "SELECT {ITEM_COLS} FROM item i
         LEFT JOIN folder f ON f.id = i.folder_id
         WHERE i.deleted_at IS NULL AND i.last_used_at IS NOT NULL
         ORDER BY i.last_used_at DESC LIMIT 1"
    );
    db.conn
        .query_row(&sql, [], row_to_item)
        .optional()
        .map_err(|e| e.to_string())
}

// ---------- setting ----------

/// Baca setting dengan galat yang terlihat. Ok(None) berarti baris
/// tidak ada atau nilainya NULL. Jalur privasi wajib memakai ini,
/// bukan get_setting yang menyamakan galat dengan kosong.
pub fn get_setting_result(db: &Db, key: &str) -> Result<Option<String>, String> {
    db.conn
        .query_row("SELECT value FROM setting WHERE key = ?1", params![key], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()
        .map(|value| value.flatten())
        .map_err(|e| e.to_string())
}

pub fn get_setting(db: &Db, key: &str) -> Option<String> {
    get_setting_result(db, key).ok().flatten()
}

/// Keadaan privasi riwayat yang sudah gagal tertutup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryPrivacyState {
    pub enabled: bool,
    pub paused: bool,
    pub notice_pending: bool,
    pub recording: bool,
}

/// Nilai privasi hanya sah sebagai "0" atau "1". Galat baca, NULL
/// yang tidak konsisten, dan nilai lain tidak pernah menyalakan
/// pencatatan. Pengguna lama yang belum menjawab banner tetap
/// ditampilkan menyala menunggu pilihan, tetapi tidak dicatat.
pub fn history_privacy_state(db: &Db) -> HistoryPrivacyState {
    let enabled = get_setting_result(db, "history_enabled");
    let paused = get_setting_result(db, "history_paused");
    let notice = get_setting_result(db, "history_privacy_notice_seen");
    let notice_pending = match &notice {
        Ok(Some(value)) if value == "0" => true,
        Ok(Some(value)) if value == "1" => false,
        // Baris hilang hanya wajar sebelum init menanamnya. Anggap
        // menunggu pilihan supaya pencatat berhenti.
        Ok(None) => true,
        _ => true,
    };
    let enabled_display = match &enabled {
        Ok(Some(value)) if value == "1" => true,
        Ok(Some(value)) if value == "0" => false,
        Ok(None) if notice_pending => true,
        _ => false,
    };
    let paused_display = match &paused {
        Ok(Some(value)) if value == "1" => true,
        Ok(Some(value)) if value == "0" => false,
        Ok(None) => false,
        _ => true,
    };
    let paused_ok = match &paused {
        Ok(None) => true,
        Ok(Some(value)) => value == "0",
        Err(_) => false,
    };
    let recording = matches!(&enabled, Ok(Some(value)) if value == "1")
        && paused_ok
        && matches!(&notice, Ok(Some(value)) if value == "1");
    HistoryPrivacyState {
        enabled: enabled_display,
        paused: paused_display,
        notice_pending,
        recording,
    }
}

pub fn set_setting(db: &Db, key: &str, value: &str) -> Result<(), String> {
    db.conn
        .execute(
            "INSERT INTO setting(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Siapkan pilihan privasi riwayat tanpa mengubah pengguna lama
/// diam-diam. Instalasi baru mulai mati (opt-in). Database lama
/// yang belum punya pilihan tetap seperti sebelumnya, tetapi
/// ditandai perlu pemberitahuan pilihan jeda/matikan/tetap.
fn init_history_privacy(conn: &Connection, first_run: bool) -> Result<(), String> {
    let enabled: Option<String> = conn
        .query_row("SELECT value FROM setting WHERE key = 'history_enabled'", [], |r| r.get(0))
        .optional().map_err(|e| e.to_string())?.flatten();
    if first_run && enabled.is_none() {
        conn.execute("INSERT OR IGNORE INTO setting(key, value) VALUES ('history_enabled', '0')", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT OR IGNORE INTO setting(key, value) VALUES ('history_privacy_notice_seen', '1')", [])
            .map_err(|e| e.to_string())?;
    } else if enabled.is_none() {
        conn.execute("INSERT OR IGNORE INTO setting(key, value) VALUES ('history_privacy_notice_seen', '0')", [])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn history_privacy_notice_pending(db: &Db) -> bool {
    history_privacy_state(db).notice_pending
}

/// Pencatatan riwayat aktif: menyala dan tidak sedang dijeda.
/// Instalasi baru menulis "0" saat seed. Nilai kosong hanya ada
/// di database lama, yang memang sebelumnya menyala.
pub fn history_recording_enabled(db: &Db) -> bool {
    history_privacy_state(db).recording
}

// ---------- riwayat clipboard ----------

pub const HISTORY_TEXT_MAX: i64 = 200;
pub const HISTORY_IMAGE_MAX: i64 = 50;

/// Satu baris riwayat untuk daftar di UI (tanpa isi lengkap).
#[derive(Debug, Serialize, Clone)]
pub struct HistoryEntry {
    pub id: i64,
    pub kind: String,
    pub preview: String,
    pub source_app: Option<String>,
    pub created_at: i64,
    pub pinned: bool,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

/// Isi lengkap satu entri riwayat, untuk pratinjau dan tempel ulang.
#[derive(Debug, Clone)]
pub struct HistoryRow {
    pub id: i64,
    pub kind: String,
    pub body: Option<String>,
    pub image: Option<Vec<u8>>,
    pub source_app: Option<String>,
    pub created_at: i64,
    pub pinned: bool,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

/// Hash FNV-1a 64-bit, ditulis hex 16 digit. Cukup untuk mengenali
/// duplikat berurutan; bukan untuk keamanan.
pub fn content_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn text_preview(body: &str) -> String {
    let one_line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > 120 {
        let cut: String = one_line.chars().take(120).collect();
        format!("{cut}…")
    } else {
        one_line
    }
}

fn image_preview(width: Option<i64>, height: Option<i64>) -> String {
    match (width, height) {
        (Some(w), Some(h)) => format!("{} {w}x{h}", tr("Gambar", "Image")),
        _ => tr("Gambar", "Image").to_string(),
    }
}

/// Entri terbaru sejenis, untuk cek duplikat berurutan.
fn latest_history(
    db: &Db,
    kind: &str,
) -> Result<Option<(i64, String, Option<String>)>, String> {
    db.conn
        .query_row(
            "SELECT id, content_hash, body FROM history WHERE kind = ?1
             ORDER BY created_at DESC, id DESC LIMIT 1",
            params![kind],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())
}

/// Buang entri paling lama yang tidak disematkan sampai jumlah
/// sejenis tidak melebihi batas.
fn evict_history(db: &Db, kind: &str, max: i64) -> Result<(), String> {
    let count: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM history WHERE kind = ?1",
            params![kind],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let excess = count - max;
    if excess > 0 {
        db.conn
            .execute(
                "DELETE FROM history WHERE id IN (
                   SELECT id FROM history WHERE kind = ?1 AND pinned = 0
                   ORDER BY created_at ASC, id ASC LIMIT ?2
                 )",
                params![kind, excess],
            )
            .map_err(|e| e.to_string())?;
        // Entri lama yang terbuang otomatis: kosongkan WAL supaya
        // isinya tidak tertinggal; VACUUM penuh hanya saat hapus
        // manual, terlalu berat untuk tiap pencatatan.
        wal_checkpoint_truncate(db)?;
    }
    Ok(())
}

/// Catat teks ke riwayat. Duplikat berurutan (isi sama dengan entri
/// teks terbaru) tidak dicatat ulang; waktu entri itu diperbarui.
pub fn insert_history_text(
    db: &Db,
    text: &str,
    source_app: Option<&str>,
) -> Result<i64, String> {
    let hash = content_hash(text.as_bytes());
    if let Some((id, old_hash, old_body)) = latest_history(db, "text")? {
        if old_hash == hash && old_body.as_deref() == Some(text) {
            db.conn
                .execute(
                    "UPDATE history SET created_at = ?1 WHERE id = ?2",
                    params![now_epoch(), id],
                )
                .map_err(|e| e.to_string())?;
            return Ok(id);
        }
    }
    db.conn
        .execute(
            "INSERT INTO history(kind, body, image, content_hash, source_app,
                                 width, height, pinned, created_at)
             VALUES ('text', ?1, NULL, ?2, ?3, NULL, NULL, 0, ?4)",
            params![text, hash, source_app, now_epoch()],
        )
        .map_err(|e| e.to_string())?;
    let id = db.conn.last_insert_rowid();
    evict_history(db, "text", HISTORY_TEXT_MAX)?;
    Ok(id)
}

/// Catat gambar (data DIB mentah) ke riwayat, aturan duplikat dan
/// batas sama seperti teks.
pub fn insert_history_image(
    db: &Db,
    dib: &[u8],
    source_app: Option<&str>,
    width: Option<i64>,
    height: Option<i64>,
) -> Result<i64, String> {
    let hash = content_hash(dib);
    if let Some((id, old_hash, _)) = latest_history(db, "image")? {
        if old_hash == hash {
            db.conn
                .execute(
                    "UPDATE history SET created_at = ?1 WHERE id = ?2",
                    params![now_epoch(), id],
                )
                .map_err(|e| e.to_string())?;
            return Ok(id);
        }
    }
    db.conn
        .execute(
            "INSERT INTO history(kind, body, image, content_hash, source_app,
                                 width, height, pinned, created_at)
             VALUES ('image', NULL, ?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![dib, hash, source_app, width, height, now_epoch()],
        )
        .map_err(|e| e.to_string())?;
    let id = db.conn.last_insert_rowid();
    evict_history(db, "image", HISTORY_IMAGE_MAX)?;
    Ok(id)
}

/// Satu halaman riwayat untuk UI. Entri disematkan selalu penuh di
/// awal halaman pertama dan di luar hitungan `limit`; entri biasa
/// diambil per halaman. `has_more` berarti masih ada entri biasa
/// sesudah halaman ini.
#[derive(Debug, Serialize, Clone)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
    pub next_offset: i64,
}

/// Daftar riwayat per halaman: disematkan dulu, lalu terbaru. Query
/// mencari isi teks (LIKE); gambar hanya ikut tampil bila query kosong.
pub fn list_history(
    db: &Db,
    query: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<HistoryPage, String> {
    let q = query.map(str::trim).filter(|s| !s.is_empty());
    let limit = limit.clamp(1, 300);
    let offset = offset.max(0);
    // substr membatasi isi teks yang ditarik untuk daftar; pratinjau
    // daftar cukup dari potongan awal ini.
    let cols = "id, kind, substr(body, 1, 4000), source_app, created_at, pinned, width, height";
    let like = q.map(|raw| {
        let escaped = raw
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });

    fn collect(rows: &mut rusqlite::Rows<'_>, out: &mut Vec<HistoryEntry>) -> Result<(), String> {
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let kind: String = row.get(1).map_err(|e| e.to_string())?;
            let body: Option<String> = row.get(2).map_err(|e| e.to_string())?;
            let width: Option<i64> = row.get(6).map_err(|e| e.to_string())?;
            let height: Option<i64> = row.get(7).map_err(|e| e.to_string())?;
            let preview = if kind == "image" {
                image_preview(width, height)
            } else {
                text_preview(&body.unwrap_or_default())
            };
            out.push(HistoryEntry {
                id: row.get(0).map_err(|e| e.to_string())?,
                kind,
                preview,
                source_app: row.get(3).map_err(|e| e.to_string())?,
                created_at: row.get(4).map_err(|e| e.to_string())?,
                pinned: row.get::<_, i64>(5).map_err(|e| e.to_string())? != 0,
                width,
                height,
            });
        }
        Ok(())
    }

    let mut entries = Vec::new();
    // Disematkan: penuh, hanya di halaman pertama, di luar hitungan.
    if offset == 0 {
        let sql = if like.is_some() {
            format!(
                "SELECT {cols} FROM history
                 WHERE pinned = 1 AND kind = 'text' AND body LIKE ?1 ESCAPE '\\'
                 ORDER BY created_at DESC, id DESC"
            )
        } else {
            format!(
                "SELECT {cols} FROM history WHERE pinned = 1
                 ORDER BY created_at DESC, id DESC"
            )
        };
        let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = match &like {
            Some(like) => stmt.query(params![like]).map_err(|e| e.to_string())?,
            None => stmt.query([]).map_err(|e| e.to_string())?,
        };
        collect(&mut rows, &mut entries)?;
    }

    // Entri biasa: ambil satu lebih banyak untuk tahu has_more.
    let sql = if like.is_some() {
        format!(
            "SELECT {cols} FROM history
             WHERE pinned = 0 AND kind = 'text' AND body LIKE ?1 ESCAPE '\\'
             ORDER BY created_at DESC, id DESC LIMIT ?2 OFFSET ?3"
        )
    } else {
        format!(
            "SELECT {cols} FROM history WHERE pinned = 0
             ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2"
        )
    };
    let mut page = Vec::new();
    {
        let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = match &like {
            Some(like) => stmt
                .query(params![like, limit + 1, offset])
                .map_err(|e| e.to_string())?,
            None => stmt
                .query(params![limit + 1, offset])
                .map_err(|e| e.to_string())?,
        };
        collect(&mut rows, &mut page)?;
    }
    let has_more = page.len() as i64 > limit;
    if has_more {
        page.truncate(limit as usize);
    }
    let loaded = page.len() as i64;
    entries.extend(page);
    Ok(HistoryPage {
        entries,
        has_more,
        next_offset: offset + loaded,
    })
}

pub fn get_history(db: &Db, id: i64) -> Result<Option<HistoryRow>, String> {
    db.conn
        .query_row(
            "SELECT id, kind, body, image, source_app, created_at, pinned, width, height
             FROM history WHERE id = ?1",
            params![id],
            |r| {
                Ok(HistoryRow {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    body: r.get(2)?,
                    image: r.get(3)?,
                    source_app: r.get(4)?,
                    created_at: r.get(5)?,
                    pinned: r.get::<_, i64>(6)? != 0,
                    width: r.get(7)?,
                    height: r.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
}

/// Isi teks riwayat, terbaru dulu, untuk makro %Clip(x)%:
/// indeks 0 adalah yang terbaru (%Clip(1)%).
pub fn history_text_bodies(db: &Db, limit: i64) -> Vec<String> {
    let Ok(mut stmt) = db.conn.prepare(
        "SELECT body FROM history WHERE kind = 'text' AND body IS NOT NULL
         ORDER BY created_at DESC, id DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(params![limit], |r| r.get::<_, String>(0)) else {
        return Vec::new();
    };
    rows.filter_map(|r| r.ok()).collect()
}

pub fn toggle_history_pin(db: &Db, id: i64, pinned: bool) -> Result<(), String> {
    db.conn
        .execute(
            "UPDATE history SET pinned = ?1 WHERE id = ?2",
            params![pinned as i64, id],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_history(db: &Db, id: i64) -> Result<(), String> {
    db.conn
        .execute("DELETE FROM history WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    purge_deleted_bytes(db)
}

/// Bersihkan riwayat: yang disematkan (pinned) tetap tinggal,
/// yang lain dihapus lalu byte lamanya dibersihkan dari berkas/WAL.
pub fn clear_history(db: &Db) -> Result<(), String> {
    db.conn
        .execute("DELETE FROM history WHERE pinned = 0", [])
        .map_err(|e| e.to_string())?;
    purge_deleted_bytes(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Db {
        let conn = Connection::open_in_memory().expect("in-memory db");
        let (fts, first) = init(&conn).expect("init");
        assert!(first, "seed pertama harus jalan");
        Db { conn, fts }
    }

    #[test]
    fn seed_only_once() {
        let db = test_db();
        let folders_before = list_folders(&db).expect("folders").len();
        let items_before = list_items(&db, None, TemplateOrder::Name).expect("items").len();
        assert!(folders_before >= 3);
        assert!(items_before >= 3);
        // Init kedua tidak menanam seed lagi.
        let (_, first_again) = init(&db.conn).expect("init ulang");
        assert!(!first_again);
        assert_eq!(list_folders(&db).expect("folders").len(), folders_before);
        assert_eq!(list_items(&db, None, TemplateOrder::Name).expect("items").len(), items_before);
    }

    #[test]
    fn ordering_three_modes_pinned_first() {
        let db = test_db();
        let beta = save_item(&db, None, None, "Urut beta", "isi beta", false).expect("beta");
        let alpha = save_item(&db, None, None, "Urut Alpha", "isi alpha", false).expect("alpha");
        let gamma = save_item(&db, None, None, "Urut gamma", "isi gamma", true).expect("gamma");
        let delta = save_item(&db, None, None, "Urut delta", "isi delta", false).expect("delta");
        // Waktu dibuat tetap supaya urutan bisa ditebak persis.
        for (id, last_used, updated) in [
            (beta, Some(300), 100),
            (alpha, Some(200), 400),
            (gamma, None, 50),
            (delta, None, 300),
        ] {
            db.conn
                .execute(
                    "UPDATE item SET last_used_at = ?1, updated_at = ?2 WHERE id = ?3",
                    params![last_used, updated, id],
                )
                .expect("atur waktu");
        }
        let ids = |order: TemplateOrder| -> Vec<i64> {
            list_items(&db, Some("Urut"), order)
                .expect("cari urut")
                .iter()
                .map(|i| i.id)
                .collect()
        };
        // Nama A-Z tidak peka huruf besar kecil; disematkan tetap di atas.
        assert_eq!(ids(TemplateOrder::Name), vec![gamma, alpha, beta, delta]);
        // Terakhir dipakai: terbaru dulu, yang belum pernah dipakai
        // di bawah urut nama.
        assert_eq!(ids(TemplateOrder::LastUsed), vec![gamma, beta, alpha, delta]);
        // Terakhir diubah: terbaru dulu lalu nama.
        assert_eq!(ids(TemplateOrder::LastUpdated), vec![gamma, alpha, delta, beta]);
        // Nilai setting rusak kembali ke nama.
        assert_eq!(TemplateOrder::from_setting(Some("acak")), TemplateOrder::Name);
        assert_eq!(TemplateOrder::from_setting(None), TemplateOrder::Name);
        assert_eq!(
            TemplateOrder::from_setting(Some("last_used")),
            TemplateOrder::LastUsed
        );
        assert_eq!(TemplateOrder::LastUpdated.as_setting(), "last_updated");
    }

    #[test]
    fn migration_drops_use_count_keeps_items() {
        // Database lama: skema item sebelum v0.7, lengkap dengan
        // kolom hitungan dan index lamanya.
        let conn = Connection::open_in_memory().expect("in-memory db");
        conn.execute_batch(
            "CREATE TABLE item (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               folder_id INTEGER,
               name TEXT NOT NULL,
               kind TEXT NOT NULL DEFAULT 'text',
               body TEXT NOT NULL DEFAULT '',
               body_format TEXT NOT NULL DEFAULT 'plain',
               abbreviation TEXT UNIQUE,
               hotkey TEXT,
               pinned INTEGER NOT NULL DEFAULT 0,
               use_count INTEGER NOT NULL DEFAULT 0,
               last_used_at INTEGER,
               created_at INTEGER NOT NULL,
               updated_at INTEGER NOT NULL,
               deleted_at INTEGER
             );
             CREATE INDEX idx_item_used
               ON item(pinned DESC, use_count DESC, last_used_at DESC);
             INSERT INTO item(name, body, pinned, use_count, last_used_at,
                              created_at, updated_at)
               VALUES ('Templat lama', 'isi yang harus utuh', 1, 42, 123, 100, 100);",
        )
        .expect("skema lama");
        let (fts, _) = init(&conn).expect("init migrasi");
        let db = Db { conn, fts };
        // Kolom dan index lama hilang, data templat utuh.
        let mut stmt = db.conn.prepare("PRAGMA table_info(item)").expect("pragma");
        let columns: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("kolom")
            .map(|c| c.expect("nama kolom"))
            .collect();
        assert!(!columns.iter().any(|c| c == "use_count"), "{columns:?}");
        let index_count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                  WHERE type = 'index' AND name = 'idx_item_used'",
                [],
                |row| row.get(0),
            )
            .expect("cek index");
        assert_eq!(index_count, 0);
        let items = list_items(&db, None, TemplateOrder::Name).expect("daftar");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Templat lama");
        assert_eq!(items[0].body, "isi yang harus utuh");
        assert!(items[0].pinned);
        assert_eq!(items[0].last_used_at, Some(123));
        // Idempoten: init kedua di database yang sudah bermigrasi
        // tidak gagal dan tidak mengubah data.
        init(&db.conn).expect("init ulang");
        assert_eq!(
            list_items(&db, None, TemplateOrder::Name).expect("daftar lagi").len(),
            1
        );
    }

    #[test]
    fn search_finds_body_text() {
        let db = test_db();
        save_item(&db, None, None, "Judul biasa", "kata kunci langka zqxw", false)
            .expect("simpan");
        let hits = list_items(&db, Some("zqxw"), TemplateOrder::Name).expect("cari");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Judul biasa");
        let none = list_items(&db, Some("tidakadaistilahini"), TemplateOrder::Name).expect("cari kosong");
        assert!(none.is_empty());
    }

    #[test]
    fn fts_query_sanitizes_input() {
        assert_eq!(fts_query("balas terima"), Some("\"balas\"* AND \"terima\"*".into()));
        assert_eq!(fts_query("  \"*()  "), None);
        assert_eq!(fts_query(""), None);
    }

    #[test]
    fn delete_folder_keeps_items() {
        let db = test_db();
        let folder = save_folder(&db, None, "Uji Folder").expect("folder");
        let item = save_item(&db, None, Some(folder), "Uji Item", "isi", false).expect("item");
        delete_folder(&db, folder).expect("hapus folder");
        let kept = get_item(&db, item).expect("ambil").expect("item masih ada");
        assert_eq!(kept.folder_id, None);
    }

    #[test]
    fn last_used_item_tracks_mark_used() {
        let db = test_db();
        assert!(last_used_item(&db).expect("awal").is_none());
        let a = save_item(&db, None, None, "Uji Terakhir", "isi", false).expect("simpan");
        mark_used(&db, a).expect("pakai");
        let last = last_used_item(&db).expect("ambil").expect("ada");
        assert_eq!(last.id, a);
        assert!(last.last_used_at.is_some());
        // Menempel lagi memperbarui waktu terakhir dipakai.
        db.conn
            .execute("UPDATE item SET last_used_at = 1 WHERE id = ?1", params![a])
            .expect("mundurkan waktu");
        mark_used(&db, a).expect("pakai lagi");
        let last = last_used_item(&db).expect("ambil lagi").expect("ada");
        assert!(last.last_used_at.expect("waktu") > 1);
    }

    #[test]
    fn setting_roundtrip() {
        let db = test_db();
        assert_eq!(get_setting(&db, "panel_width"), None);
        set_setting(&db, "panel_width", "860").expect("simpan lebar");
        set_setting(&db, "hotkey_panel", "ctrl+alt+u").expect("simpan hotkey");
        assert_eq!(get_setting(&db, "panel_width").as_deref(), Some("860"));
        assert_eq!(get_setting(&db, "hotkey_panel").as_deref(), Some("ctrl+alt+u"));
        // Tulis ulang menimpa, bukan menambah baris.
        set_setting(&db, "panel_width", "900").expect("timpa lebar");
        assert_eq!(get_setting(&db, "panel_width").as_deref(), Some("900"));
        // Instalasi baru opt-in: mati sampai pengguna menyalakan.
        assert!(!history_recording_enabled(&db));
        assert!(!history_privacy_notice_pending(&db));
        set_setting(&db, "history_enabled", "1").expect("nyalakan");
        assert!(history_recording_enabled(&db));
        set_setting(&db, "history_paused", "1").expect("jeda");
        assert!(!history_recording_enabled(&db));
        set_setting(&db, "history_paused", "0").expect("lanjut");
        set_setting(&db, "history_enabled", "0").expect("matikan");
        assert!(!history_recording_enabled(&db));
    }

    #[test]
    fn legacy_history_stays_on_until_user_chooses() {
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory");
        conn.execute_batch(
            "CREATE TABLE folder (id INTEGER PRIMARY KEY, name TEXT, position INTEGER, created_at INTEGER, updated_at INTEGER);
             CREATE TABLE item (id INTEGER PRIMARY KEY, folder_id INTEGER, name TEXT, body TEXT, pinned INTEGER, last_used_at INTEGER, created_at INTEGER, updated_at INTEGER, deleted_at INTEGER);
             INSERT INTO item(name, body, pinned, created_at, updated_at) VALUES ('Lama', 'isi', 0, 1, 1);",
        ).expect("database lama");
        let (fts, first) = init(&conn).expect("init lama");
        assert!(!first);
        let db = Db { conn, fts };
        // Banner belum dijawab: pencatat ditahan, pilihan lama utuh.
        assert!(!history_recording_enabled(&db));
        assert!(history_privacy_notice_pending(&db));
        set_setting(&db, "history_enabled", "1").expect("tetap menyala");
        set_setting(&db, "history_privacy_notice_seen", "1").expect("jawab banner");
        assert!(history_recording_enabled(&db));
    }

    #[test]
    fn clear_history_keeps_pinned_and_soft_delete_purges_body() {
        let db = test_db();
        let pinned = insert_history_text(&db, "tetap disematkan", None).expect("semat");
        toggle_history_pin(&db, pinned, true).expect("pin");
        insert_history_text(&db, "buang saya", None).expect("catat");
        clear_history(&db).expect("bersihkan");
        let entries = list_history(&db, None, 10, 0).expect("daftar").entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, pinned);
        let item = save_item(&db, None, None, "Rahasia uji", "isi rahasia uji", false).expect("simpan");
        delete_item(&db, item).expect("hapus lunak");
        let body: String = db.conn.query_row("SELECT body FROM item WHERE id = ?1", params![item], |r| r.get(0)).expect("baca");
        assert_eq!(body, "");
    }

    #[test]
    fn history_text_eviction_keeps_pinned() {
        let db = test_db();
        let pinned = insert_history_text(&db, "teks disematkan", None).expect("semat");
        toggle_history_pin(&db, pinned, true).expect("pin");
        for i in 0..205 {
            insert_history_text(&db, &format!("teks nomor {i}"), None).expect("catat");
        }
        let entries = list_history(&db, None, 300, 0).expect("daftar").entries;
        assert_eq!(entries.len() as i64, HISTORY_TEXT_MAX);
        assert!(entries.iter().any(|e| e.id == pinned && e.pinned));
        // Yang paling lama tidak disematkan terbuang, yang terbaru tinggal.
        assert!(!entries.iter().any(|e| e.preview == "teks nomor 0"));
        assert!(entries.iter().any(|e| e.preview == "teks nomor 204"));
        // Disematkan tampil paling atas.
        assert_eq!(entries[0].id, pinned);
    }

    #[test]
    fn history_image_eviction_limit() {
        let db = test_db();
        for i in 0..55u8 {
            insert_history_image(&db, &[i; 16], None, Some(4), Some(4)).expect("catat gambar");
        }
        let entries = list_history(&db, None, 300, 0).expect("daftar").entries;
        assert_eq!(entries.len() as i64, HISTORY_IMAGE_MAX);
        assert!(entries.iter().all(|e| e.kind == "image"));
        assert_eq!(entries[0].preview, "Gambar 4x4");
    }

    #[test]
    fn history_consecutive_duplicate_not_recorded_twice() {
        let db = test_db();
        let a = insert_history_text(&db, "isi sama", None).expect("a");
        let b = insert_history_text(&db, "isi sama", None).expect("b");
        assert_eq!(a, b);
        assert_eq!(list_history(&db, None, 300, 0).expect("daftar").entries.len(), 1);
        insert_history_text(&db, "isi lain", None).expect("lain");
        // Tidak lagi berurutan: dicatat sebagai entri baru.
        let c = insert_history_text(&db, "isi sama", None).expect("c");
        assert_ne!(c, a);
        assert_eq!(list_history(&db, None, 300, 0).expect("daftar").entries.len(), 3);

        let img_a = insert_history_image(&db, &[7u8; 8], None, None, None).expect("gambar a");
        let img_b = insert_history_image(&db, &[7u8; 8], None, None, None).expect("gambar b");
        assert_eq!(img_a, img_b);
    }

    #[test]
    fn history_search_text_only_and_clear_keeps_pinned() {
        let db = test_db();
        insert_history_text(&db, "catatan belanja mingguan", None).expect("teks");
        let pinned = insert_history_text(&db, "catatan penting", None).expect("penting");
        toggle_history_pin(&db, pinned, true).expect("pin");
        insert_history_image(&db, &[1u8; 8], None, Some(2), Some(2)).expect("gambar");
        let hits = list_history(&db, Some("belanja"), 20, 0).expect("cari").entries;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, "text");
        // Query tidak mengembalikan gambar.
        let hits = list_history(&db, Some("catatan"), 20, 0).expect("cari catatan").entries;
        assert_eq!(hits.len(), 2);
        clear_history(&db).expect("bersihkan");
        let left = list_history(&db, None, 20, 0).expect("daftar").entries;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, pinned);
    }

    #[test]
    fn history_pages_of_twenty_pinned_outside_count() {
        let db = test_db();
        let pinned = insert_history_text(&db, "catatan disematkan", None).expect("semat");
        toggle_history_pin(&db, pinned, true).expect("pin");
        for i in 0..45 {
            insert_history_text(&db, &format!("catatan nomor {i}"), None).expect("catat");
        }
        let first = list_history(&db, None, 20, 0).expect("halaman 1");
        assert_eq!(first.entries.len(), 21); // 1 disematkan + 20 biasa
        assert_eq!(first.entries[0].id, pinned);
        assert!(first.has_more);
        assert_eq!(first.next_offset, 20);
        let second = list_history(&db, None, 20, first.next_offset).expect("halaman 2");
        assert_eq!(second.entries.len(), 20);
        assert!(second.entries.iter().all(|e| !e.pinned));
        assert!(second.has_more);
        let third = list_history(&db, None, 20, second.next_offset).expect("halaman 3");
        assert_eq!(third.entries.len(), 5);
        assert!(!third.has_more);
        // Tidak ada yang dobel antar halaman.
        let mut ids: Vec<i64> = first
            .entries
            .iter()
            .chain(second.entries.iter())
            .chain(third.entries.iter())
            .map(|e| e.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 46);
        // Pencarian juga per halaman, disematkan cocok tetap di luar hitungan.
        let hits = list_history(&db, Some("catatan"), 20, 0).expect("cari 1");
        assert_eq!(hits.entries.len(), 21);
        assert!(hits.has_more);
        let hits2 = list_history(&db, Some("catatan"), 20, hits.next_offset).expect("cari 2");
        assert_eq!(hits2.entries.len(), 20);
        assert!(hits2.entries.iter().all(|e| !e.pinned));
    }
    #[test]
    fn history_privacy_invalid_and_error_fail_closed() {
        let db = test_db();
        set_setting(&db, "history_enabled", "2").expect("nilai rusak");
        set_setting(&db, "history_paused", "0").expect("tidak jeda");
        set_setting(&db, "history_privacy_notice_seen", "1").expect("banner selesai");
        let state = history_privacy_state(&db);
        assert!(!state.enabled);
        assert!(!state.recording);

        set_setting(&db, "history_enabled", "1").expect("nyala sah");
        set_setting(&db, "history_paused", "rusak").expect("jeda rusak");
        let state = history_privacy_state(&db);
        assert!(state.paused);
        assert!(!state.recording);

        db.conn.execute("UPDATE setting SET value = NULL WHERE key = 'history_enabled'", []).expect("null");
        assert_eq!(get_setting_result(&db, "history_enabled"), Ok(None));
        assert!(!history_recording_enabled(&db));

        db.conn.execute("DROP TABLE setting", []).expect("jatuhkan setting");
        assert!(get_setting_result(&db, "history_enabled").is_err());
        let state = history_privacy_state(&db);
        assert!(!state.enabled);
        assert!(state.paused);
        assert!(state.notice_pending);
        assert!(!state.recording);
    }
}
