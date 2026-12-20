//! Database Blitzeur: SQLite (WAL) + FTS5.
//!
//! Skema disederhanakan dari rancangan: folder, item, meta, setting.
//! Kolom kind/body_format/abbreviation/hotkey disiapkan untuk fase
//! berikutnya, tapi v0.1 hanya memakai item teks biasa.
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
         INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_version', '1');",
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
                params![folder_id, name, body, *pinned as i64, now],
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
}
