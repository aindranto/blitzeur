//! Database Blitzeur: SQLite (WAL) + FTS5.
//!
//! Skema disederhanakan dari rancangan: folder, item, meta, setting.
//! Kolom kind/body_format/abbreviation/hotkey disiapkan untuk fase
//! berikutnya, tapi v0.1 hanya memakai item teks biasa. v0.2 menambah
//! tabel history (riwayat clipboard teks dan gambar) secara aditif;
//! schema_version naik ke 2 tanpa menghapus data lama.
//!
//! FTS5 memakai tabel external content dengan trigger sinkron. Kalau
//! pembuatan tabel FTS5 gagal (SQLite tanpa FTS5), pencarian jatuh ke
//! LIKE supaya aplikasi tetap jalan; rusqlite "bundled" normalnya
//! sudah mengaktifkan FTS5.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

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
    pub use_count: i64,
    pub last_used_at: Option<i64>,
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
           use_count INTEGER NOT NULL DEFAULT 0,
           last_used_at INTEGER,
           created_at INTEGER NOT NULL,
           updated_at INTEGER NOT NULL,
           deleted_at INTEGER
         );
         CREATE INDEX IF NOT EXISTS idx_item_folder ON item(folder_id, name);
         CREATE INDEX IF NOT EXISTS idx_item_used ON item(pinned DESC, use_count DESC, last_used_at DESC);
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
         INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_version', '2');
         UPDATE meta SET value = '2'
           WHERE key = 'schema_version' AND CAST(value AS INTEGER) < 2;",
    )
    .map_err(|e| e.to_string())?;

    let fts = init_fts(conn);
    let first_run = seed_if_needed(conn)?;
    Ok((fts, first_run))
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

const ITEM_COLS: &str = "i.id, i.folder_id, f.name, i.name, i.body, i.pinned, i.use_count, i.last_used_at";
const ITEM_ORDER: &str =
    "ORDER BY i.pinned DESC, i.use_count DESC, i.last_used_at DESC, i.name COLLATE NOCASE ASC";

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        folder_name: row.get(2)?,
        name: row.get(3)?,
        body: row.get(4)?,
        pinned: row.get::<_, i64>(5)? != 0,
        use_count: row.get(6)?,
        last_used_at: row.get(7)?,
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

pub fn list_items(db: &Db, query: Option<&str>) -> Result<Vec<Item>, String> {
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
                     {ITEM_ORDER} LIMIT 200"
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
             {ITEM_ORDER} LIMIT 200"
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
         {ITEM_ORDER} LIMIT 500"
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
        return Err("Nama templat tidak boleh kosong.".to_string());
    }
    if body.trim().is_empty() {
        return Err("Isi templat tidak boleh kosong.".to_string());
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
                return Err("Templat tidak ditemukan.".to_string());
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

/// Hapus lunak: baris ditandai deleted_at, tidak langsung hilang.
pub fn delete_item(db: &Db, id: i64) -> Result<(), String> {
    db.conn
        .execute(
            "UPDATE item SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            params![now_epoch(), id],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_folder(db: &Db, id: Option<i64>, name: &str) -> Result<i64, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Nama folder tidak boleh kosong.".to_string());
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
                return Err("Folder tidak ditemukan.".to_string());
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

pub fn mark_used(db: &Db, id: i64) -> Result<(), String> {
    db.conn
        .execute(
            "UPDATE item SET use_count = use_count + 1, last_used_at = ?1 WHERE id = ?2",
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

pub fn get_setting(db: &Db, key: &str) -> Option<String> {
    db.conn
        .query_row("SELECT value FROM setting WHERE key = ?1", params![key], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()
        .ok()
        .flatten()
        .flatten()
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

/// Pencatatan riwayat aktif: menyala dan tidak sedang dijeda.
/// Bawaan menyala, tidak dijeda.
pub fn history_recording_enabled(db: &Db) -> bool {
    let enabled = get_setting(db, "history_enabled").as_deref() != Some("0");
    let paused = get_setting(db, "history_paused").as_deref() == Some("1");
    enabled && !paused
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
    pub sensitive: bool,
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

/// Apakah teks terlihat seperti sandi atau token? Fungsi murni.
/// Yang ditandai: awalan token dikenal, JWT, blok PEM, pola nomor
/// kartu 13-19 digit, dan token panjang tanpa spasi yang campur
/// huruf dengan angka/simbol. Kalimat biasa (ada spasi), URL pendek,
/// alamat surel, dan slug/nama berkas huruf kecil tidak ditandai.
pub fn looks_sensitive(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if t.contains("-----BEGIN") {
        return true;
    }
    for prefix in ["sk-", "ghp_", "gho_", "AKIA", "xoxb-"] {
        if t.starts_with(prefix) {
            return true;
        }
    }
    // JWT: tiga bagian dipisah titik, diawali eyJ, tanpa spasi.
    if t.starts_with("eyJ") && !t.chars().any(char::is_whitespace) && t.matches('.').count() == 2 {
        return true;
    }
    // Pola kartu: hanya digit, spasi, dan strip; total 13-19 digit.
    if t.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
        && t.chars().next().is_some_and(|c| c.is_ascii_digit())
        && t.chars().last().is_some_and(|c| c.is_ascii_digit())
    {
        let digits = t.chars().filter(|c| c.is_ascii_digit()).count();
        if (13..=19).contains(&digits) {
            return true;
        }
    }
    let has_space = t.chars().any(char::is_whitespace);
    if has_space {
        return false;
    }
    // URL pendek bukan rahasia, kecuali membawa parameter token.
    let lower = t.to_ascii_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://"))
        && t.len() < 80
        && !lower.contains("token=")
        && !lower.contains("key=")
        && !lower.contains("password")
    {
        return false;
    }
    // Alamat surel biasa.
    if let Some((local, domain)) = t.split_once('@') {
        if !local.is_empty()
            && domain.contains('.')
            && !domain.contains('@')
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._%+-@".contains(c))
        {
            return false;
        }
    }
    // Slug atau nama berkas huruf kecil dengan pemisah, mis.
    // "laporan-bulanan-2026.pdf", bukan token.
    if t.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
        && t.chars().any(|c| "._-".contains(c))
    {
        return false;
    }
    // Token panjang tanpa spasi: campuran huruf dan angka/simbol.
    let char_count = t.chars().count();
    if char_count >= 20 {
        let has_alpha = t.chars().any(|c| c.is_alphabetic());
        let has_digit_or_symbol = t.chars().any(|c| !c.is_alphabetic());
        if has_alpha && has_digit_or_symbol {
            return true;
        }
    }
    false
}

fn text_preview(body: &str) -> String {
    if looks_sensitive(body) {
        return "Tersembunyi: terlihat seperti sandi atau token".to_string();
    }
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
        (Some(w), Some(h)) => format!("Gambar {w}x{h}"),
        _ => "Gambar".to_string(),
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

/// Daftar riwayat: disematkan dulu, lalu terbaru. Query mencari isi
/// teks (LIKE); gambar hanya ikut tampil bila query kosong.
pub fn list_history(db: &Db, query: Option<&str>) -> Result<Vec<HistoryEntry>, String> {
    let q = query.map(str::trim).filter(|s| !s.is_empty());
    // substr membatasi isi teks yang ditarik untuk daftar; pratinjau
    // dan cek sensitif cukup dari potongan awal ini. Isi lengkap
    // dicek lagi di get_history sebelum ditampilkan.
    let cols = "id, kind, substr(body, 1, 4000), source_app, created_at, pinned, width, height";
    let order = "ORDER BY pinned DESC, created_at DESC, id DESC LIMIT 300";
    let mut out = Vec::new();
    let mut collect = |rows: &mut rusqlite::Rows<'_>| -> Result<(), String> {
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let kind: String = row.get(1).map_err(|e| e.to_string())?;
            let body: Option<String> = row.get(2).map_err(|e| e.to_string())?;
            let width: Option<i64> = row.get(6).map_err(|e| e.to_string())?;
            let height: Option<i64> = row.get(7).map_err(|e| e.to_string())?;
            let (preview, sensitive) = if kind == "image" {
                (image_preview(width, height), false)
            } else {
                let body = body.unwrap_or_default();
                (text_preview(&body), looks_sensitive(&body))
            };
            out.push(HistoryEntry {
                id: row.get(0).map_err(|e| e.to_string())?,
                kind,
                preview,
                sensitive,
                source_app: row.get(3).map_err(|e| e.to_string())?,
                created_at: row.get(4).map_err(|e| e.to_string())?,
                pinned: row.get::<_, i64>(5).map_err(|e| e.to_string())? != 0,
                width,
                height,
            });
        }
        Ok(())
    };
    match q {
        Some(raw) => {
            let escaped = raw
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let like = format!("%{escaped}%");
            let sql = format!(
                "SELECT {cols} FROM history
                 WHERE kind = 'text' AND body LIKE ?1 ESCAPE '\\' {order}"
            );
            let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
            let mut rows = stmt.query(params![like]).map_err(|e| e.to_string())?;
            collect(&mut rows)?;
        }
        None => {
            let sql = format!("SELECT {cols} FROM history {order}");
            let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
            let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
            collect(&mut rows)?;
        }
    }
    Ok(out)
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
    Ok(())
}

/// Bersihkan riwayat: yang disematkan tetap tinggal.
pub fn clear_history(db: &Db) -> Result<(), String> {
    db.conn
        .execute("DELETE FROM history WHERE pinned = 0", [])
        .map_err(|e| e.to_string())?;
    Ok(())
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
        let items_before = list_items(&db, None).expect("items").len();
        assert!(folders_before >= 3);
        assert!(items_before >= 3);
        // Init kedua tidak menanam seed lagi.
        let (_, first_again) = init(&db.conn).expect("init ulang");
        assert!(!first_again);
        assert_eq!(list_folders(&db).expect("folders").len(), folders_before);
        assert_eq!(list_items(&db, None).expect("items").len(), items_before);
    }

    #[test]
    fn ordering_pinned_then_use_count() {
        let db = test_db();
        let a = save_item(&db, None, None, "Uji A", "isi a", false).expect("a");
        let b = save_item(&db, None, None, "Uji B", "isi b", false).expect("b");
        let c = save_item(&db, None, None, "Uji C", "isi c", true).expect("c");
        mark_used(&db, a).expect("pakai a");
        mark_used(&db, a).expect("pakai a lagi");
        mark_used(&db, b).expect("pakai b");
        let items = list_items(&db, Some("Uji")).expect("cari uji");
        let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
        // Disematkan dulu (C), lalu use_count terbesar (A=2, B=1).
        assert_eq!(ids, vec![c, a, b]);
    }

    #[test]
    fn search_finds_body_text() {
        let db = test_db();
        save_item(&db, None, None, "Judul biasa", "kata kunci langka zqxw", false)
            .expect("simpan");
        let hits = list_items(&db, Some("zqxw")).expect("cari");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Judul biasa");
        let none = list_items(&db, Some("tidakadaistilahini")).expect("cari kosong");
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
        assert_eq!(last.use_count, 1);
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
        assert!(history_recording_enabled(&db));
        set_setting(&db, "history_paused", "1").expect("jeda");
        assert!(!history_recording_enabled(&db));
        set_setting(&db, "history_paused", "0").expect("lanjut");
        set_setting(&db, "history_enabled", "0").expect("matikan");
        assert!(!history_recording_enabled(&db));
    }

    #[test]
    fn history_text_eviction_keeps_pinned() {
        let db = test_db();
        let pinned = insert_history_text(&db, "teks disematkan", None).expect("semat");
        toggle_history_pin(&db, pinned, true).expect("pin");
        for i in 0..205 {
            insert_history_text(&db, &format!("teks nomor {i}"), None).expect("catat");
        }
        let entries = list_history(&db, None).expect("daftar");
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
        let entries = list_history(&db, None).expect("daftar");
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
        assert_eq!(list_history(&db, None).expect("daftar").len(), 1);
        insert_history_text(&db, "isi lain", None).expect("lain");
        // Tidak lagi berurutan: dicatat sebagai entri baru.
        let c = insert_history_text(&db, "isi sama", None).expect("c");
        assert_ne!(c, a);
        assert_eq!(list_history(&db, None).expect("daftar").len(), 3);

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
        let hits = list_history(&db, Some("belanja")).expect("cari");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, "text");
        // Query tidak mengembalikan gambar.
        let hits = list_history(&db, Some("catatan")).expect("cari catatan");
        assert_eq!(hits.len(), 2);
        clear_history(&db).expect("bersihkan");
        let left = list_history(&db, None).expect("daftar");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, pinned);
    }

    #[test]
    fn sensitive_detection_positive() {
        assert!(looks_sensitive("sk-abc123def456ghi789jkl"));
        assert!(looks_sensitive("ghp_abc123def456ghi789jkl012"));
        assert!(looks_sensitive("gho_abc123def456ghi789jkl012"));
        assert!(looks_sensitive("AKIAIOSFODNN7EXAMPLE"));
        assert!(looks_sensitive("xoxb-123456789012-abcdefghijkl"));
        assert!(looks_sensitive(
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3AAAAA"
        ));
        assert!(looks_sensitive("4111 1111 1111 1111"));
        assert!(looks_sensitive("4111-1111-1111-1111"));
        assert!(looks_sensitive("-----BEGIN PRIVATE KEY-----"));
        assert!(looks_sensitive("aB3$xY9!qW7#eR5&tY2*uI8"));
        assert!(looks_sensitive("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn sensitive_detection_negative() {
        assert!(!looks_sensitive("Selamat pagi, terima kasih atas pesannya."));
        assert!(!looks_sensitive("halo dunia"));
        assert!(!looks_sensitive("https://contoh.id/artikel-baru"));
        assert!(!looks_sensitive("nama.panjang@contoh.co.id"));
        assert!(!looks_sensitive("0812-3456-7890"));
        assert!(!looks_sensitive("laporan-bulanan-desember-2026.pdf"));
        assert!(!looks_sensitive("aaaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!looks_sensitive(""));
        assert!(!looks_sensitive("   "));
    }

    #[test]
    fn sensitive_preview_is_masked() {
        let db = test_db();
        insert_history_text(&db, "sk-abc123def456ghi789jkl", None).expect("catat");
        let entries = list_history(&db, None).expect("daftar");
        assert_eq!(entries.len(), 1);
        assert!(entries[0].sensitive);
        assert_eq!(
            entries[0].preview,
            "Tersembunyi: terlihat seperti sandi atau token"
        );
    }
}
