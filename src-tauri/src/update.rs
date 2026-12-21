//! Cek update ke rilis publik GitHub. Satu-satunya fungsi jaringan
//! Blitzeur: hanya meminta data rilis terbaru repo sendiri, tanpa
//! mengirim data pengguna apa pun. Tidak ada unduh atau pasang
//! otomatis; membuka halaman rilis tetap tindakan pengguna.

use std::cmp::Ordering;
use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

pub const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/aindranto/blitzeur/releases/latest";
const RELEASE_PAGE_PREFIX: &str = "https://github.com/aindranto/blitzeur/releases/tag/";
/// Cek otomatis paling sering sekali sehari.
pub const AUTO_CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateStatus {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub checked_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub release_url: String,
}

pub fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Versi semver sederhana: "v0.8.0", "0.8.0", "0.8", prerelease
/// sesudah tanda hubung. None untuk format rusak.
fn parse_version(raw: &str) -> Option<([u64; 3], bool)> {
    let text = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    if text.is_empty() {
        return None;
    }
    let (core, prerelease) = match text.split_once('-') {
        Some((core, pre)) => {
            if pre.is_empty() {
                return None;
            }
            (core, true)
        }
        None => (text, false),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut parts = [0u64; 3];
    let mut count = 0;
    for piece in core.split('.') {
        if count >= 3 || piece.is_empty() || !piece.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts[count] = piece.parse().ok()?;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some((parts, prerelease))
}

/// Banding dua versi. None bila salah satu formatnya rusak.
/// Prerelease lebih lama dari rilis penuh dengan angka sama.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let (pa, pre_a) = parse_version(a)?;
    let (pb, pre_b) = parse_version(b)?;
    match pa.cmp(&pb) {
        Ordering::Equal => Some(match (pre_a, pre_b) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => Ordering::Equal,
        }),
        other => Some(other),
    }
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    compare_versions(latest, current) == Some(Ordering::Greater)
}

/// URL halaman rilis yang tetap untuk satu versi yang sah. URL dari
/// jaringan tidak pernah dibuka apa adanya; yang dibuka selalu
/// bentuk tetap ini sesudah versinya terverifikasi.
pub fn release_url_for(version: &str) -> Option<String> {
    parse_version(version)?;
    let clean = version.trim().strip_prefix('v').unwrap_or(version.trim());
    Some(format!("{RELEASE_PAGE_PREFIX}v{clean}"))
}

/// Parse respons API rilis terbaru GitHub. Tag wajib versi sah dan
/// html_url, bila ada, wajib menunjuk halaman rilis repo ini;
/// URL yang dipakai tetap bentuk tetap dari versi.
pub fn parse_release(json: &str) -> Result<ReleaseInfo, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "respons rilis tidak terbaca".to_string())?;
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "respons rilis tanpa tag".to_string())?;
    let version = tag.trim().strip_prefix('v').unwrap_or(tag.trim()).to_string();
    let release_url =
        release_url_for(&version).ok_or_else(|| "tag rilis bukan versi sah".to_string())?;
    if let Some(html_url) = value.get("html_url").and_then(|v| v.as_str()) {
        if html_url != release_url {
            return Err("alamat rilis tidak sesuai repo".to_string());
        }
    }
    Ok(ReleaseInfo {
        version,
        release_url,
    })
}

/// Keputusan cek otomatis: hanya bila sakelar nyala dan cek
/// terakhir belum ada atau sudah lewat sehari. Jam yang mundur
/// (cek terakhir di masa depan) dianggap belum waktunya.
pub fn should_auto_check(enabled: bool, last_checked_at: Option<i64>, now: i64) -> bool {
    if !enabled {
        return false;
    }
    match last_checked_at {
        None => true,
        Some(last) => now.saturating_sub(last) >= AUTO_CHECK_INTERVAL_SECS,
    }
}

/// Minta rilis terbaru ke GitHub. Timeout total wajar, User-Agent
/// jelas berisi nama dan versi aplikasi, tanpa data pengguna.
pub fn fetch_latest(current_version: &str) -> Result<UpdateStatus, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .timeout_write(Duration::from_secs(5))
        .user_agent(&format!("Blitzeur/{current_version}"))
        .build();
    let response = agent
        .get(RELEASES_LATEST_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|_| "permintaan rilis gagal".to_string())?;
    let mut body = String::new();
    response
        .into_reader()
        .take(256 * 1024)
        .read_to_string(&mut body)
        .map_err(|_| "respons rilis tidak terbaca".to_string())?;
    let release = parse_release(&body)?;
    Ok(UpdateStatus {
        current_version: current_version.to_string(),
        update_available: is_newer(&release.version, current_version),
        latest_version: release.version,
        release_url: release.release_url,
        checked_at: now_epoch(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_newer_equal_older() {
        assert_eq!(compare_versions("0.8.0", "0.7.1"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.8.0", "0.8.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("0.7.1", "0.8.0"), Some(Ordering::Less));
        assert_eq!(compare_versions("1.0.0", "0.99.99"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.8", "0.8.0"), Some(Ordering::Equal));
        assert!(is_newer("0.8.1", "0.8.0"));
        assert!(!is_newer("0.8.0", "0.8.0"));
        assert!(!is_newer("0.7.9", "0.8.0"));
    }

    #[test]
    fn compare_tag_v_and_prerelease() {
        assert_eq!(compare_versions("v0.8.0", "0.7.1"), Some(Ordering::Greater));
        assert_eq!(compare_versions("v0.8.0", "v0.8.0"), Some(Ordering::Equal));
        assert_eq!(
            compare_versions("0.8.0-beta.1", "0.8.0"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("0.8.0", "0.8.0-beta.1"),
            Some(Ordering::Greater)
        );
    }

    #[test]
    fn compare_broken_format() {
        assert_eq!(compare_versions("bukan-versi", "0.8.0"), None);
        assert_eq!(compare_versions("0.8.x", "0.8.0"), None);
        assert_eq!(compare_versions("", "0.8.0"), None);
        assert_eq!(compare_versions("0.8.0.1", "0.8.0"), None);
        assert_eq!(compare_versions("0..8", "0.8.0"), None);
        assert!(!is_newer("rusak", "0.8.0"));
    }

    #[test]
    fn parse_release_synthetic() {
        let json = r#"{
            "tag_name": "v0.9.0",
            "html_url": "https://github.com/aindranto/blitzeur/releases/tag/v0.9.0",
            "name": "Blitzeur v0.9.0",
            "draft": false,
            "prerelease": false
        }"#;
        let release = parse_release(json).expect("parse");
        assert_eq!(release.version, "0.9.0");
        assert_eq!(
            release.release_url,
            "https://github.com/aindranto/blitzeur/releases/tag/v0.9.0"
        );
    }

    #[test]
    fn parse_release_rejects_foreign_url_and_bad_tag() {
        let foreign = r#"{
            "tag_name": "v0.9.0",
            "html_url": "https://example.com/aindranto/blitzeur/releases/tag/v0.9.0"
        }"#;
        assert!(parse_release(foreign).is_err());
        let bad_tag = r#"{"tag_name": "rilis-terbaru"}"#;
        assert!(parse_release(bad_tag).is_err());
        assert!(parse_release("{}").is_err());
        assert!(parse_release("bukan json").is_err());
        // Tanpa html_url tetap jalan, URL dibangun dari versi.
        let no_url = r#"{"tag_name": "v1.0.0"}"#;
        assert_eq!(
            parse_release(no_url).expect("parse").release_url,
            "https://github.com/aindranto/blitzeur/releases/tag/v1.0.0"
        );
    }

    #[test]
    fn auto_check_decision() {
        let now = 1_800_000_000;
        // Sakelar mati: tidak pernah, walau belum pernah cek.
        assert!(!should_auto_check(false, None, now));
        assert!(!should_auto_check(false, Some(now - 10 * 86400), now));
        // Nyala dan belum pernah cek: jalan.
        assert!(should_auto_check(true, None, now));
        // Nyala tapi belum sehari: tunggu.
        assert!(!should_auto_check(true, Some(now - 3600), now));
        assert!(!should_auto_check(
            true,
            Some(now - AUTO_CHECK_INTERVAL_SECS + 1),
            now
        ));
        // Sudah sehari atau lebih: jalan.
        assert!(should_auto_check(
            true,
            Some(now - AUTO_CHECK_INTERVAL_SECS),
            now
        ));
        assert!(should_auto_check(true, Some(now - 7 * 86400), now));
        // Jam mundur: cek terakhir di masa depan, jangan cek lagi.
        assert!(!should_auto_check(true, Some(now + 3600), now));
    }
}
