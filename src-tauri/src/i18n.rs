//! Bahasa antarmuka yang dipilih pengguna.
//!
//! Bahasa aktif disimpan global supaya pesan kesalahan dari modul
//! dalam (database, clipboard, tempel) ikut bahasa terpilih tanpa
//! meneruskan parameter ke semua fungsi. Nilai awal Indonesia;
//! `load_settings` dan perintah `set_language` memperbaruinya.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Indonesian,
    English,
}

impl Language {
    pub fn from_setting(value: Option<&str>) -> Language {
        match value {
            Some("en") => Language::English,
            _ => Language::Indonesian,
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Language::Indonesian => "id",
            Language::English => "en",
        }
    }

    pub fn is_english(self) -> bool {
        matches!(self, Language::English)
    }
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_language(language: Language) {
    ENGLISH.store(language.is_english(), Ordering::Relaxed);
}

pub fn language() -> Language {
    if ENGLISH.load(Ordering::Relaxed) {
        Language::English
    } else {
        Language::Indonesian
    }
}

/// Pilih teks sesuai bahasa aktif.
pub fn tr<'a>(indonesian: &'a str, english: &'a str) -> &'a str {
    if ENGLISH.load(Ordering::Relaxed) {
        english
    } else {
        indonesian
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_setting_roundtrip() {
        assert_eq!(Language::from_setting(None), Language::Indonesian);
        assert_eq!(Language::from_setting(Some("id")), Language::Indonesian);
        assert_eq!(Language::from_setting(Some("en")), Language::English);
        assert_eq!(Language::from_setting(Some("aneh")), Language::Indonesian);
        assert_eq!(Language::English.as_setting(), "en");
        assert_eq!(Language::Indonesian.as_setting(), "id");
    }
}
