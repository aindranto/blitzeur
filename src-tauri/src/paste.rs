//! Mesin tempel Blitzeur (Windows).
//!
//! Alur: periksa jendela tujuan masih ada dan tidak elevated di atas
//! kita, simpan isi clipboard lama (teks atau gambar DIB), tulis isi
//! yang akan ditempel, kembalikan fokus ke jendela tujuan, kirim
//! Ctrl+V lewat SendInput, lalu pulihkan clipboard lama hanya kalau
//! nomor urut clipboard masih sama dengan yang kita tulis. Tanpa
//! retry otomatis, batas total 2 detik.
//!
//! Setiap penulisan clipboard oleh Blitzeur sendiri menandai penanda
//! supresi (nomor urut sesudah tulis + jendela waktu singkat) supaya
//! pencatat riwayat di clipboard.rs tidak mencatat tulisan kita
//! sendiri sebagai riwayat baru.
//!
//! Semua panggilan Win32 lewat crate `windows` 0.62. Nilai format
//! clipboard ditulis sebagai konstanta ABI tetap (CF_UNICODETEXT=13,
//! CF_DIB=8) supaya tidak perlu fitur Win32_System_Ole.

use crate::i18n::tr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Batas ukuran gambar DIB yang dicatat/dipulihkan: 10 MB.
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// Batas ukuran teks riwayat: 1 MB (byte UTF-16 di clipboard).
pub const MAX_HISTORY_TEXT_BYTES: usize = 1024 * 1024;
/// Batas teks snapshot untuk pemulihan: jauh lebih longgar supaya
/// clipboard lama pengguna tetap pulih walau teksnya besar.
const MAX_SNAPSHOT_TEXT_BYTES: usize = 64 * 1024 * 1024;

/// Isi clipboard yang bisa dibaca Blitzeur.
#[derive(Debug, Clone)]
pub enum ClipboardData {
    Text(String),
    /// Data DIB mentah (BITMAPINFOHEADER + piksel), format CF_DIB.
    Image(Vec<u8>),
}

/// Hasil baca clipboard untuk %Clip()%. Sensitive berarti isi
/// tidak dibaca sama sekali.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipRead {
    Text(String),
    Sensitive,
    Empty,
}

/// Format yang disintesis Windows dari format lain yang ikut
/// disnapshot, jadi tidak perlu disimpan terpisah.
pub fn format_has_snapshot_equivalent(format: u32, formats: &[u32]) -> bool {
    let has = |wanted: u32| formats.contains(&wanted);
    match format {
        // CF_TEXT, CF_OEMTEXT, CF_LOCALE, CF_DSPTEXT dari Unicode.
        1 | 7 | 16 | 0x81 => has(13),
        // CF_BITMAP, CF_PALETTE, CF_DSPBITMAP dari DIB/DIBV5.
        2 | 9 | 0x82 => has(8) || has(17),
        _ => false,
    }
}

/// Format handle GDI/pemilik yang tidak bisa disnapshot sebagai
/// byte HGLOBAL dengan aman.
pub fn format_is_unsupported_handle(format: u32) -> bool {
    matches!(format, 2 | 3 | 9 | 14 | 0x80..=0x83) || (0x300..=0x3ff).contains(&format)
}

/// Keputusan pulihkan clipboard, fungsi murni supaya bisa diuji.
/// Pulihkan hanya kalau tidak ada pihak lain yang menulis clipboard
/// sesudah kita (nomor urut tidak berubah).
pub fn should_restore_clipboard(written_seq: u32, current_seq: u32) -> bool {
    written_seq == current_seq
}

// ---------- penanda supresi penulisan sendiri ----------

/// Nomor urut clipboard tepat sesudah penulisan terakhir kita.
static OWN_WRITE_SEQ: AtomicU32 = AtomicU32::new(0);
/// Batas waktu penanda (epoch milidetik). Sesudah lewat, penanda
/// tidak berlaku lagi.
static OWN_WRITE_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
/// Jendela supresi sesudah menulis. Peristiwa WM_CLIPBOARDUPDATE
/// untuk tulisan kita datang nyaris seketika; 2 detik longgar untuk
/// thread pencatat yang lambat bangun, dan nomor urut yang persis
/// sama membuat salinan pengguna sesudahnya tidak ikut tersupresi
/// (nomor urutnya pasti berbeda).
const OWN_WRITE_WINDOW_MS: u64 = 2000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn mark_own_write(seq: u32) {
    OWN_WRITE_UNTIL_MS.store(now_ms() + OWN_WRITE_WINDOW_MS, Ordering::SeqCst);
    OWN_WRITE_SEQ.store(seq, Ordering::SeqCst);
}

/// Apakah perubahan clipboard bernomor urut `seq` adalah tulisan
/// Blitzeur sendiri yang harus dilewati pencatat riwayat?
/// Keputusan penanda sensitif Windows, fungsi murni untuk tes.
/// Exclude hadir berarti jangan monitor. CanInclude/CanUpload
/// bernilai 0 berarti aplikasi sumber melarang riwayat/cloud,
/// jadi Blitzeur tidak mencatatnya sama sekali.
/// Keadaan satu penanda DWORD clipboard. Unreadable berarti
/// formatnya ada/terdaftar gagal tetapi nilainya tidak terbaca
/// utuh: gagal tertutup, dianggap sensitif.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerState {
    Absent,
    Value(u32),
    Unreadable,
}

pub fn clipboard_marked_sensitive(
    exclude_present: bool,
    can_include: MarkerState,
    can_upload: MarkerState,
) -> bool {
    exclude_present
        || matches!(can_include, MarkerState::Unreadable | MarkerState::Value(0))
        || matches!(can_upload, MarkerState::Unreadable | MarkerState::Value(0))
}

pub fn own_write_suppressed(seq: u32) -> bool {
    seq != 0
        && seq == OWN_WRITE_SEQ.load(Ordering::SeqCst)
        && now_ms() <= OWN_WRITE_UNTIL_MS.load(Ordering::SeqCst)
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HWND, POINT, RECT};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
        QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::core::PCWSTR;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindow,
        SetForegroundWindow, SW_SHOWNORMAL,
    };

    use super::{
        format_has_snapshot_equivalent, format_is_unsupported_handle, tr, ClipRead, ClipboardData,
        MAX_HISTORY_TEXT_BYTES, MAX_IMAGE_BYTES, MAX_SNAPSHOT_TEXT_BYTES,
    };

    /// CF_UNICODETEXT, nilai tetap dari Win32.
    const CF_UNICODETEXT: u32 = 13;
    /// CF_DIB, nilai tetap dari Win32.
    const CF_DIB: u32 = 8;

    pub fn foreground_hwnd() -> Option<isize> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            None
        } else {
            Some(hwnd.0 as isize)
        }
    }

    pub fn cursor_pos() -> Option<(i32, i32)> {
        let mut point = POINT { x: 0, y: 0 };
        let ok = unsafe { GetCursorPos(&mut point) };
        if ok.is_ok() {
            Some((point.x, point.y))
        } else {
            None
        }
    }

    /// Titik tengah jendela `hwnd` dalam koordinat layar.
    pub fn window_center(hwnd: isize) -> Option<(i32, i32)> {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = unsafe { GetWindowRect(hwnd_from(hwnd), &mut rect) };
        if ok.is_err() {
            return None;
        }
        Some((
            rect.left + (rect.right - rect.left) / 2,
            rect.top + (rect.bottom - rect.top) / 2,
        ))
    }

    pub fn clipboard_sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn hwnd_from(raw: isize) -> HWND {
        HWND(raw as *mut c_void)
    }

    /// Apakah proses `pid` berjalan elevated (administrator)?
    /// None kalau tidak bisa diperiksa.
    fn process_elevated(pid: u32) -> Option<bool> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let result = token_elevated(process);
            let _ = CloseHandle(process);
            result
        }
    }

    fn own_elevated() -> bool {
        unsafe { token_elevated(GetCurrentProcess()).unwrap_or(false) }
    }

    unsafe fn token_elevated(process: HANDLE) -> Option<bool> {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        let _ = CloseHandle(token);
        if ok.is_ok() {
            Some(elevation.TokenIsElevated != 0)
        } else {
            None
        }
    }

    /// Nama berkas exe pemilik clipboard saat ini, mis. "chrome.exe".
    /// None kalau pemilik tidak diketahui atau tidak bisa diperiksa;
    /// pencatat riwayat tetap jalan tanpa nama sumber.
    pub fn clipboard_owner_app() -> Option<String> {
        let owner = unsafe { GetClipboardOwner() }.ok()?;
        if owner.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(owner, Some(&mut pid));
        }
        if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
            return None;
        }
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            // PROCESS_NAME_FORMAT(0) = PROCESS_NAME_WIN32 (jalur DOS).
            let ok = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_FORMAT(0),
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            );
            let _ = CloseHandle(process);
            ok.ok()?;
            let len = (size as usize).min(buf.len());
            let path = String::from_utf16_lossy(&buf[..len]);
            let path = path.trim_end_matches('\0');
            let name = path.rsplit('\\').next().unwrap_or(path).trim();
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        }
    }

    /// Buka clipboard dengan beberapa percobaan singkat, karena
    /// aplikasi lain bisa sedang memegangnya sesaat.
    fn open_clipboard() -> Result<(), String> {
        for attempt in 0..10 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(());
            }
            if attempt < 9 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Err(tr("Clipboard sedang dipakai aplikasi lain. Coba lagi sebentar.", "The clipboard is in use by another app. Try again in a moment.").to_string())
    }

    /// Baca isi clipboard yang sedang terbuka sebagai byte mentah.
    /// Clipboard harus sudah dibuka pemanggil.
    unsafe fn read_clipboard_bytes(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
        if IsClipboardFormatAvailable(format).is_err() {
            return None;
        }
        let handle = GetClipboardData(format).ok()?;
        if handle.0.is_null() {
            return None;
        }
        let hglobal = windows::Win32::Foundation::HGLOBAL(handle.0);
        let size = GlobalSize(hglobal);
        if size == 0 || size > max_bytes {
            return None;
        }
        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(hglobal);
        Some(bytes)
    }

    fn bytes_to_text(bytes: &[u8]) -> Option<String> {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|&unit| unit != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    /// Baca isi clipboard: teks didahulukan bila ada, gambar DIB
    /// hanya bila tidak ada teks. Excel dan aplikasi kantor lain
    /// menaruh teks sekaligus gambar sel di clipboard; mendahulukan
    /// gambar membuat salinan sel tercatat sebagai gambar. Screenshot
    /// dan salin gambar murni tidak membawa teks, tetap tertangkap.
    fn read_clipboard(max_text_bytes: usize) -> Option<ClipboardData> {
        open_clipboard().ok()?;
        let data = unsafe {
            match read_clipboard_bytes(CF_UNICODETEXT, max_text_bytes)
                .and_then(|bytes| bytes_to_text(&bytes))
            {
                Some(text) if !text.is_empty() => Some(ClipboardData::Text(text)),
                _ => read_clipboard_bytes(CF_DIB, MAX_IMAGE_BYTES)
                    .map(ClipboardData::Image),
            }
        };
        unsafe {
            let _ = CloseClipboard();
        }
        data
    }

    /// Baca clipboard untuk pencatat riwayat (teks dibatasi 1 MB).
    pub fn read_clipboard_data() -> Option<ClipboardData> {
        read_clipboard(MAX_HISTORY_TEXT_BYTES)
    }

    fn registered_format(name: &str) -> u32 {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }
    }

    fn marker_state(format: u32) -> super::MarkerState {
        if format == 0 {
            return super::MarkerState::Unreadable;
        }
        if unsafe { IsClipboardFormatAvailable(format) }.is_err() {
            return super::MarkerState::Absent;
        }
        match unsafe { read_clipboard_bytes(format, 4) } {
            Some(bytes) if bytes.len() >= 4 => {
                super::MarkerState::Value(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            }
            _ => super::MarkerState::Unreadable,
        }
    }

    fn markers_sensitive() -> bool {
        let exclude = registered_format("ExcludeClipboardContentFromMonitorProcessing");
        let include = registered_format("CanIncludeInClipboardHistory");
        let upload = registered_format("CanUploadToCloudClipboard");
        // Registrasi format gagal berarti penanda tidak bisa
        // dipastikan: gagal tertutup.
        if exclude == 0 {
            return true;
        }
        super::clipboard_marked_sensitive(
            unsafe { IsClipboardFormatAvailable(exclude) }.is_ok(),
            marker_state(include),
            marker_state(upload),
        )
    }

    /// Periksa penanda sensitif sebelum isi clipboard dibaca.
    /// Gagal membuka clipboard dianggap sensitif.
    pub fn clipboard_is_sensitive() -> bool {
        if open_clipboard().is_err() { return true; }
        let result = markers_sensitive();
        unsafe { let _ = CloseClipboard(); }
        result
    }


    struct MarkerFormats {
        exclude: u32,
        include: u32,
        upload: u32,
    }

    fn marker_formats() -> Option<MarkerFormats> {
        let formats = MarkerFormats {
            exclude: registered_format("ExcludeClipboardContentFromMonitorProcessing"),
            include: registered_format("CanIncludeInClipboardHistory"),
            upload: registered_format("CanUploadToCloudClipboard"),
        };
        if formats.exclude == 0 || formats.include == 0 || formats.upload == 0 {
            None
        } else {
            Some(formats)
        }
    }

    /// Snapshot clipboard lama dalam satu OpenClipboard: semua
    /// format HGLOBAL yang bisa dibaca, termasuk teks dan DIB
    /// sekaligus, plus nilai persis ketiga penanda sensitif.
    /// Format handle GDI dan format yang terlalu besar/gagal dibaca
    /// ditandai unsupported supaya pemanggil memberi tahu pengguna
    /// sesudah tempel, bukan menghilangkannya diam-diam.
    struct ClipboardSnapshot {
        entries: Vec<(u32, Vec<u8>)>,
        unsupported: bool,
    }

    fn format_name(format: u32) -> Option<String> {
        if format < 0xc000 {
            return None;
        }
        let mut buf = vec![0u16; 256];
        let len = unsafe { GetClipboardFormatNameW(format, &mut buf) };
        if len <= 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]))
    }

    fn is_auxiliary_ole_format(format: u32) -> bool {
        // Format pendamping OLE dari salinan kaya. Isi utamanya
        // (teks, HTML, RTF, DIB, berkas) tetap disnapshot; format
        // ini menunjuk objek pemilik lama dan tidak bisa dipindah.
        matches!(
            format_name(format).as_deref(),
            Some("DataObject")
                | Some("Ole Private Data")
                | Some("Embed Source")
                | Some("Object Descriptor")
                | Some("Link Source")
                | Some("Link Source Descriptor")
        )
    }

    fn snapshot_clipboard() -> Result<ClipboardSnapshot, String> {
        let markers = marker_formats().ok_or_else(|| {
            tr(
                "Penanda privasi clipboard tidak bisa dipastikan. Tidak ada yang ditempel.",
                "Clipboard privacy markers could not be verified. Nothing was pasted.",
            )
            .to_string()
        })?;
        let seq_before = clipboard_sequence();
        open_clipboard()?;
        let owner_before = unsafe { GetClipboardOwner() }.ok().map(|h| h.0 as isize);
        let result = (|| {
            let mut formats = Vec::new();
            let mut format = unsafe { EnumClipboardFormats(0) };
            while format != 0 && formats.len() < 256 {
                if formats.contains(&format) {
                    break;
                }
                formats.push(format);
                format = unsafe { EnumClipboardFormats(format) };
            }
            let mut entries: Vec<(u32, Vec<u8>)> = Vec::new();
            let mut unsupported = format != 0;
            let mut total_bytes = 0usize;
            for format in &formats {
                let format = *format;
                if format == markers.exclude || format == markers.include || format == markers.upload {
                    // Penanda dibaca mentah dan dipulihkan satu per
                    // satu. Gagal baca berarti berhenti sebelum
                    // clipboard lama ditimpa.
                    let bytes = unsafe { read_clipboard_bytes(format, 1024 * 1024) }.ok_or_else(|| {
                        tr(
                            "Penanda privasi clipboard lama tidak terbaca. Tidak ada yang ditempel.",
                            "The previous clipboard privacy marker could not be read. Nothing was pasted.",
                        )
                        .to_string()
                    })?;
                    total_bytes += bytes.len();
                    entries.push((format, bytes));
                    continue;
                }
                if format_has_snapshot_equivalent(format, &formats)
                    || is_auxiliary_ole_format(format)
                {
                    continue;
                }
                if format_is_unsupported_handle(format) {
                    unsupported = true;
                    continue;
                }
                let remaining = MAX_SNAPSHOT_TEXT_BYTES.saturating_sub(total_bytes);
                if remaining == 0 {
                    unsupported = true;
                    continue;
                }
                match unsafe { read_clipboard_bytes(format, remaining) } {
                    Some(bytes) => {
                        total_bytes += bytes.len();
                        entries.push((format, bytes));
                    }
                    None => unsupported = true,
                }
            }
            let owner_after = unsafe { GetClipboardOwner() }.ok().map(|h| h.0 as isize);
            if clipboard_sequence() != seq_before || owner_after != owner_before {
                return Err(tr(
                    "Clipboard berubah saat dibaca. Coba tempel lagi.",
                    "The clipboard changed while it was being read. Try pasting again.",
                )
                .to_string());
            }
            Ok(ClipboardSnapshot { entries, unsupported })
        })();
        unsafe { let _ = CloseClipboard(); }
        result
    }

    /// Baca riwayat dalam satu kali buka clipboard: penanda,
    /// pemilik, isi, dan nomor urut diperiksa pada keadaan yang
    /// sama. Bila urut/pemilik berubah di tengah, hasil dibuang.
    pub fn read_history_clipboard() -> Option<(ClipboardData, Option<String>)> {
        let seq_before = clipboard_sequence();
        open_clipboard().ok()?;
        let owner_before = unsafe { GetClipboardOwner() }.ok().map(|h| h.0 as isize);
        let result = if markers_sensitive() {
            None
        } else {
            let data = unsafe {
                match read_clipboard_bytes(CF_UNICODETEXT, MAX_HISTORY_TEXT_BYTES)
                    .and_then(|bytes| bytes_to_text(&bytes))
                {
                    Some(text) if !text.is_empty() => Some(ClipboardData::Text(text)),
                    _ => read_clipboard_bytes(CF_DIB, MAX_IMAGE_BYTES)
                        .map(ClipboardData::Image),
                }
            };
            let owner_after = unsafe { GetClipboardOwner() }.ok().map(|h| h.0 as isize);
            if clipboard_sequence() != seq_before || owner_after != owner_before {
                None
            } else {
                data.map(|d| (d, clipboard_owner_app()))
            }
        };
        unsafe { let _ = CloseClipboard(); }
        result
    }

    /// Baca %Clip()% atomik: penanda dan isi dalam satu
    /// OpenClipboard. Sensitif berarti isi tidak dibaca.
    pub fn read_clipboard_text_checked() -> ClipRead {
        let seq_before = clipboard_sequence();
        if open_clipboard().is_err() {
            return ClipRead::Sensitive;
        }
        let owner_before = unsafe { GetClipboardOwner() }.ok().map(|h| h.0 as isize);
        let result = if markers_sensitive() {
            ClipRead::Sensitive
        } else {
            let text = unsafe {
                read_clipboard_bytes(CF_UNICODETEXT, MAX_SNAPSHOT_TEXT_BYTES)
                    .and_then(|bytes| bytes_to_text(&bytes))
            };
            let owner_after = unsafe { GetClipboardOwner() }.ok().map(|h| h.0 as isize);
            if clipboard_sequence() != seq_before || owner_after != owner_before {
                ClipRead::Sensitive
            } else {
                match text {
                    Some(text) if !text.is_empty() => ClipRead::Text(text),
                    _ => ClipRead::Empty,
                }
            }
        };
        unsafe { let _ = CloseClipboard(); }
        result
    }

    pub fn read_clipboard_text() -> Option<String> {
        match read_clipboard_text_checked() {
            ClipRead::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Waktu lokal sekarang dan offset zona waktu (menit ke timur
    /// UTC), untuk makro %ExTime%. Offset dari Bias zona waktu:
    /// UTC = lokal + Bias, jadi offset = -Bias. Indonesia tidak
    /// memakai daylight saving, jadi StandardBias/DaylightBias
    /// tidak ikut dihitung.
    pub fn local_now() -> (crate::macros::DateTime, Option<i32>) {
        let st = unsafe { GetLocalTime() };
        let now = crate::macros::DateTime {
            year: st.wYear as i32,
            month: st.wMonth as u32,
            day: st.wDay as u32,
            hour: st.wHour as u32,
            minute: st.wMinute as u32,
            second: st.wSecond as u32,
        };
        let mut tz = TIME_ZONE_INFORMATION::default();
        let result = unsafe { GetTimeZoneInformation(&mut tz) };
        // TIME_ZONE_ID_INVALID = 0xFFFFFFFF.
        let offset = if result == u32::MAX {
            None
        } else {
            Some(-tz.Bias)
        };
        (now, offset)
    }

    fn alloc_clipboard_bytes(bytes: &[u8]) -> Result<windows::Win32::Foundation::HGLOBAL, String> {
        unsafe {
            let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).map_err(|_| {
                tr("Gagal menyiapkan clipboard.", "Failed to prepare the clipboard.").to_string()
            })?;
            let ptr = GlobalLock(hglobal) as *mut u8;
            if ptr.is_null() {
                let _ = GlobalFree(Some(hglobal));
                return Err(tr(
                    "Gagal menyiapkan clipboard.",
                    "Failed to prepare the clipboard.",
                )
                .to_string());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(hglobal);
            Ok(hglobal)
        }
    }

    /// Tulis beberapa format dalam satu OpenClipboard. Bila satu
    /// format gagal, clipboard dikosongkan dalam buka yang sama
    /// supaya isi templat tidak tertinggal tanpa penanda.
    fn write_clipboard_entries(entries: &[(u32, Vec<u8>)]) -> Result<(), String> {
        let mut allocated = Vec::new();
        for (format, bytes) in entries {
            match alloc_clipboard_bytes(bytes) {
                Ok(hglobal) => allocated.push((*format, hglobal)),
                Err(e) => {
                    for (_, hglobal) in allocated {
                        unsafe { let _ = GlobalFree(Some(hglobal)); }
                    }
                    return Err(e);
                }
            }
        }
        if let Err(e) = open_clipboard() {
            for (_, hglobal) in allocated {
                unsafe { let _ = GlobalFree(Some(hglobal)); }
            }
            return Err(e);
        }
        let mut remaining = allocated.into_iter().peekable();
        let mut failed = unsafe { EmptyClipboard() }.is_err();
        while !failed {
            let Some((format, hglobal)) = remaining.next() else { break };
            // Sesudah SetClipboardData berhasil, kepemilikan memori
            // pindah ke sistem dan tidak boleh dibebaskan sendiri.
            if unsafe { SetClipboardData(format, Some(HANDLE(hglobal.0))) }.is_err() {
                unsafe { let _ = GlobalFree(Some(hglobal)); }
                failed = true;
            }
        }
        if failed {
            let _ = unsafe { EmptyClipboard() };
            for (_, hglobal) in remaining {
                unsafe { let _ = GlobalFree(Some(hglobal)); }
            }
        }
        unsafe { let _ = CloseClipboard(); }
        super::mark_own_write(clipboard_sequence());
        if failed {
            Err(tr(
                "Gagal menulis ke clipboard. Clipboard dikosongkan supaya isi templat tidak tertinggal.",
                "Failed to write to the clipboard. The clipboard was cleared so template content was not left behind.",
            )
            .to_string())
        } else {
            Ok(())
        }
    }

    fn clear_clipboard() -> Result<(), String> {
        write_clipboard_entries(&[])
    }

    /// Entri penanda untuk tulisan sementara Blitzeur: jangan
    /// monitor, jangan masuk riwayat Windows, jangan unggah cloud.
    fn protection_entries() -> Result<Vec<(u32, Vec<u8>)>, String> {
        let markers = marker_formats().ok_or_else(|| {
            tr(
                "Penanda privasi clipboard tidak bisa dipastikan. Tidak ada yang ditempel.",
                "Clipboard privacy markers could not be verified. Nothing was pasted.",
            )
            .to_string()
        })?;
        Ok(vec![
            (markers.exclude, 1u32.to_le_bytes().to_vec()),
            (markers.include, 0u32.to_le_bytes().to_vec()),
            (markers.upload, 0u32.to_le_bytes().to_vec()),
        ])
    }

    fn write_clipboard_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
        write_clipboard_entries(&[(format, bytes.to_vec())])
    }

    /// Tulis teks unicode ke clipboard.
    pub fn write_clipboard_text(text: &str) -> Result<(), String> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        write_clipboard_bytes(CF_UNICODETEXT, &bytes)
    }

    /// Tulis gambar DIB mentah ke clipboard.
    pub fn write_clipboard_image(dib: &[u8]) -> Result<(), String> {
        write_clipboard_bytes(CF_DIB, dib)
    }

    fn data_entry(data: &ClipboardData) -> (u32, Vec<u8>) {
        match data {
            ClipboardData::Text(text) => {
                let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                (
                    CF_UNICODETEXT,
                    wide.iter().flat_map(|unit| unit.to_le_bytes()).collect(),
                )
            }
            ClipboardData::Image(dib) => (CF_DIB, dib.clone()),
        }
    }

    /// Tulis isi tempel sementara beserta penanda privasi dalam
    /// satu penulisan.
    fn write_temporary_data(data: &ClipboardData) -> Result<(), String> {
        let mut entries = vec![data_entry(data)];
        entries.extend(protection_entries()?);
        write_clipboard_entries(&entries)
    }

    fn write_temporary_text(text: &str) -> Result<(), String> {
        write_temporary_data(&ClipboardData::Text(text.to_string()))
    }

    /// Pulihkan snapshot lama dalam satu penulisan. Snapshot kosong
    /// berarti clipboard dikosongkan, bukan isi templat ditinggal.
    fn restore_snapshot(snapshot: &ClipboardSnapshot) -> Result<(), String> {
        if snapshot.entries.is_empty() {
            clear_clipboard()
        } else {
            write_clipboard_entries(&snapshot.entries)
        }
    }

    fn unsupported_snapshot_warning() -> String {
        tr(
            "Tempel selesai, tetapi sebagian format clipboard lama tidak bisa dipulihkan. Format teks, gambar, dan penanda privasi yang terbaca sudah dipulihkan.",
            "Pasting finished, but some previous clipboard formats could not be restored. Readable text, image, and privacy markers were restored.",
        )
        .to_string()
    }

    fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send_ctrl_v() -> Result<(), String> {
        let inputs = [
            key_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
            key_input(VK_V, KEYBD_EVENT_FLAGS(0)),
            key_input(VK_V, KEYEVENTF_KEYUP),
            key_input(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(tr("Windows menolak kiriman tombol tempel.", "Windows rejected the paste keystroke.").to_string())
        }
    }

    /// Periksa jendela tujuan: masih ada dan tidak elevated di atas
    /// kita. Mengembalikan HWND tujuan bila ada.
    fn check_target(target: Option<isize>) -> Result<Option<HWND>, String> {
        let Some(raw) = target else {
            return Ok(None);
        };
        let hwnd = hwnd_from(raw);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(tr("Jendela tujuan sudah tertutup sebelum isi ditempel.", "The target window closed before pasting.").to_string());
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid != 0 && pid != unsafe { GetCurrentProcessId() } {
            if process_elevated(pid) == Some(true) && !own_elevated() {
                return Err(
                    "Windows memblokir penempelan ke aplikasi yang berjalan sebagai administrator. Jalankan aplikasi itu tanpa hak admin, atau pakai tombol Salin lalu tempel manual."
                        .to_string(),
                );
            }
        }
        Ok(Some(hwnd))
    }

    /// Jalur tempel bersama untuk teks dan gambar. Panel harus sudah
    /// disembunyikan oleh pemanggil sebelum fungsi ini jalan.
    fn paste_data(target: Option<isize>, data: &ClipboardData) -> Result<(), String> {
        let started = Instant::now();
        let deadline = Duration::from_millis(2000);
        let check_deadline = |started: Instant| -> Result<(), String> {
            if started.elapsed() > deadline {
                Err(tr("Penempelan melebihi 2 detik dan dihentikan. Coba lagi, atau salin ke clipboard.", "Pasting took over 2 seconds and was stopped. Try again, or copy to the clipboard.").to_string())
            } else {
                Ok(())
            }
        };

        let target_hwnd = check_target(target)?;

        let old = snapshot_clipboard()?;
        write_temporary_data(data)?;
        let written_seq = clipboard_sequence();
        check_deadline(started)?;

        if let Some(hwnd) = target_hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        send_ctrl_v()?;
        std::thread::sleep(Duration::from_millis(150));
        check_deadline(started)?;

        let current_seq = clipboard_sequence();
        if super::should_restore_clipboard(written_seq, current_seq) {
            restore_snapshot(&old)?;
            if old.unsupported {
                return Err(unsupported_snapshot_warning());
            }
        }
        Ok(())
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(tr("Windows menolak kiriman tombol.", "Windows rejected the keystroke.").to_string())
        }
    }

    fn unicode_input(unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: unit,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    /// Ketik teks per karakter Unicode (makro Print), dalam batch
    /// kecil supaya aplikasi tujuan tidak kehilangan ketikan.
    /// Baris baru diketik sebagai Enter, tab sebagai Tab.
    fn type_text(text: &str) -> Result<(), String> {
        let mut inputs: Vec<INPUT> = Vec::new();
        let flush = |inputs: &mut Vec<INPUT>| -> Result<(), String> {
            let result = send_inputs(inputs);
            inputs.clear();
            std::thread::sleep(Duration::from_millis(10));
            result
        };
        for ch in text.chars() {
            match ch {
                '\n' => {
                    inputs.push(key_input(VIRTUAL_KEY(0x0D), KEYBD_EVENT_FLAGS(0)));
                    inputs.push(key_input(VIRTUAL_KEY(0x0D), KEYEVENTF_KEYUP));
                }
                '\r' => {}
                '\t' => {
                    inputs.push(key_input(VIRTUAL_KEY(0x09), KEYBD_EVENT_FLAGS(0)));
                    inputs.push(key_input(VIRTUAL_KEY(0x09), KEYEVENTF_KEYUP));
                }
                _ => {
                    let mut buf = [0u16; 2];
                    for unit in ch.encode_utf16(&mut buf) {
                        inputs.push(unicode_input(*unit, KEYEVENTF_UNICODE));
                        inputs.push(unicode_input(
                            *unit,
                            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        ));
                    }
                }
            }
            if inputs.len() >= 64 {
                flush(&mut inputs)?;
            }
        }
        flush(&mut inputs)
    }

    /// Tekan urutan tombol makro Control, jeda sudah dijepit parser.
    fn send_control(actions: &[crate::macros::ControlAction]) -> Result<(), String> {
        for action in actions {
            match action {
                crate::macros::ControlAction::Delay(ms) => {
                    std::thread::sleep(Duration::from_millis(*ms));
                }
                crate::macros::ControlAction::Key { mods, vk } => {
                    let mut inputs: Vec<INPUT> = Vec::new();
                    for m in mods {
                        inputs.push(key_input(VIRTUAL_KEY(*m), KEYBD_EVENT_FLAGS(0)));
                    }
                    inputs.push(key_input(VIRTUAL_KEY(*vk), KEYBD_EVENT_FLAGS(0)));
                    inputs.push(key_input(VIRTUAL_KEY(*vk), KEYEVENTF_KEYUP));
                    for m in mods.iter().rev() {
                        inputs.push(key_input(VIRTUAL_KEY(*m), KEYEVENTF_KEYUP));
                    }
                    send_inputs(&inputs)?;
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        }
        Ok(())
    }

    /// Buka file, alamat web, atau program (makro Open). Pemanggil
    /// wajib sudah meminta konfirmasi pengguna. Hasil > 32 berarti
    /// berhasil menurut kontrak ShellExecuteW.
    fn open_target(target: &str) -> Result<(), String> {
        let operation: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let file: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(operation.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(if crate::i18n::language().is_english() {
                format!("Could not open {target}. Check that the target still exists.")
            } else {
                format!("Tidak bisa membuka {target}. Periksa targetnya masih ada.")
            })
        }
    }

    /// Jalankan urutan segmen makro ke jendela tujuan. Pemeriksaan
    /// administrator dan fokus dilakukan sekali di awal; clipboard
    /// lama disnapshot sekali dan dipulihkan di akhir bila tidak
    /// ada pihak lain yang menulis di tengah. Batas total urutan
    /// 20 detik di luar jeda Control yang sudah dijepit parser.
    pub fn execute_segments(
        target: Option<isize>,
        segments: &[crate::macros::Segment],
    ) -> Result<(), String> {
        let started = Instant::now();
        for segment in segments {
            if let crate::macros::Segment::Open { target, derived } = segment {
                crate::macros::validate_open_target(target, *derived, crate::i18n::language())?;
            }
        }
        let target_hwnd = check_target(target)?;
        let old = snapshot_clipboard()?;
        let mut last_written_seq: Option<u32> = None;

        if let Some(hwnd) = target_hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            std::thread::sleep(Duration::from_millis(60));
        }

        let mut result: Result<(), String> = Ok(());
        for segment in segments {
            if started.elapsed() > Duration::from_millis(20_000) {
                result = Err(
                    tr("Urutan makro melebihi 20 detik dan dihentikan di tengah.", "The macro sequence took over 20 seconds and was stopped midway.").to_string(),
                );
                break;
            }
            result = match segment {
                crate::macros::Segment::Text(text) => {
                    if text.is_empty() {
                        Ok(())
                    } else {
                        write_temporary_text(text).and_then(|()| {
                            last_written_seq = Some(clipboard_sequence());
                            send_ctrl_v()
                        })
                    }
                }
                crate::macros::Segment::Print(text) => type_text(text),
                crate::macros::Segment::Control(actions) => send_control(actions),
                crate::macros::Segment::Open { target, derived } => {
                    crate::macros::validate_open_target(target, *derived, crate::i18n::language())
                        .and_then(|()| open_target(target))
                        .map(|()| {
                        // Beri aplikasi yang baru dibuka waktu tampil
                        // sebelum segmen berikutnya jalan.
                        std::thread::sleep(Duration::from_millis(300));
                    })
                }
            };
            if result.is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        if let Some(written_seq) = last_written_seq {
            if super::should_restore_clipboard(written_seq, clipboard_sequence()) {
                match restore_snapshot(&old) {
                    Ok(()) if old.unsupported && result.is_ok() => {
                        result = Err(unsupported_snapshot_warning());
                    }
                    Ok(()) => {}
                    Err(e) if result.is_ok() => result = Err(e),
                    Err(_) => {}
                }
            }
        }
        result
    }

    pub fn paste_text(target: Option<isize>, text: &str) -> Result<(), String> {
        paste_data(target, &ClipboardData::Text(text.to_string()))
    }

    pub fn paste_image(target: Option<isize>, dib: &[u8]) -> Result<(), String> {
        paste_data(target, &ClipboardData::Image(dib.to_vec()))
    }

    /// Buka satu URL https di browser bawaan (halaman rilis).
    /// Pemanggil wajib memvalidasi URL-nya lebih dulu.
    pub fn open_url(url: &str) -> Result<(), String> {
        open_target(url)
    }
}

#[cfg(windows)]
pub use win::{
    clipboard_owner_app, clipboard_sequence, cursor_pos, execute_segments, foreground_hwnd,
    clipboard_is_sensitive, local_now, open_url, paste_image, paste_text, read_clipboard_data, read_history_clipboard,
    read_clipboard_text, read_clipboard_text_checked,
    window_center,
    write_clipboard_image, write_clipboard_text,
};

#[cfg(not(windows))]
pub fn foreground_hwnd() -> Option<isize> {
    None
}

#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}

#[cfg(not(windows))]
pub fn window_center(_hwnd: isize) -> Option<(i32, i32)> {
    None
}

#[cfg(not(windows))]
pub fn clipboard_sequence() -> u32 {
    0
}

#[cfg(not(windows))]
pub fn clipboard_owner_app() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn read_clipboard_data() -> Option<ClipboardData> {
    None
}

#[cfg(not(windows))]
pub fn clipboard_is_sensitive() -> bool {
    true
}

#[cfg(not(windows))]
pub fn read_history_clipboard() -> Option<(ClipboardData, Option<String>)> {
    None
}

#[cfg(not(windows))]
pub fn write_clipboard_text(_text: &str) -> Result<(), String> {
    Err(tr("Clipboard hanya didukung di Windows pada versi ini.", "The clipboard is only supported on Windows in this version.").to_string())
}

#[cfg(not(windows))]
pub fn write_clipboard_image(_dib: &[u8]) -> Result<(), String> {
    Err(tr("Clipboard hanya didukung di Windows pada versi ini.", "The clipboard is only supported on Windows in this version.").to_string())
}

#[cfg(not(windows))]
pub fn read_clipboard_text() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn read_clipboard_text_checked() -> ClipRead {
    ClipRead::Sensitive
}

#[cfg(not(windows))]
pub fn local_now() -> (crate::macros::DateTime, Option<i32>) {
    (
        crate::macros::DateTime {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        },
        None,
    )
}

#[cfg(not(windows))]
pub fn execute_segments(
    _target: Option<isize>,
    _segments: &[crate::macros::Segment],
) -> Result<(), String> {
    Err(tr("Penempelan hanya didukung di Windows pada versi ini.", "Pasting is only supported on Windows in this version.").to_string())
}

#[cfg(not(windows))]
pub fn paste_text(_target: Option<isize>, _text: &str) -> Result<(), String> {
    Err(tr("Penempelan hanya didukung di Windows pada versi ini.", "Pasting is only supported on Windows in this version.").to_string())
}

#[cfg(not(windows))]
pub fn open_url(_url: &str) -> Result<(), String> {
    Err(crate::i18n::tr(
        "Membuka halaman hanya didukung di Windows pada versi ini.",
        "Opening pages is only supported on Windows in this version.",
    )
    .to_string())
}

#[cfg(not(windows))]
pub fn paste_image(_target: Option<isize>, _dib: &[u8]) -> Result<(), String> {
    Err(tr("Penempelan hanya didukung di Windows pada versi ini.", "Pasting is only supported on Windows in this version.").to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        clipboard_marked_sensitive, format_has_snapshot_equivalent,
        format_is_unsupported_handle, mark_own_write, own_write_suppressed,
        should_restore_clipboard,
    };

    #[test]
    fn restore_only_when_sequence_unchanged() {
        assert!(should_restore_clipboard(42, 42));
        assert!(!should_restore_clipboard(42, 43));
        assert!(!should_restore_clipboard(42, 41));
        assert!(should_restore_clipboard(0, 0));
    }

    #[test]
    fn sensitive_markers_block_recording() {
        use super::MarkerState::*;
        assert!(clipboard_marked_sensitive(true, Absent, Absent));
        assert!(clipboard_marked_sensitive(false, Value(0), Absent));
        assert!(clipboard_marked_sensitive(false, Absent, Value(0)));
        assert!(clipboard_marked_sensitive(false, Unreadable, Absent));
        assert!(clipboard_marked_sensitive(false, Absent, Unreadable));
        assert!(!clipboard_marked_sensitive(false, Value(1), Value(1)));
        assert!(!clipboard_marked_sensitive(false, Absent, Absent));
    }

    #[test]
    fn own_write_suppression_matches_sequence_only() {
        mark_own_write(1234);
        assert!(own_write_suppressed(1234));
        // Salinan pihak lain sesudahnya bernomor urut berbeda.
        assert!(!own_write_suppressed(1235));
        assert!(!own_write_suppressed(0));
    }
    #[test]
    fn snapshot_format_equivalents_and_handles() {
        assert!(format_has_snapshot_equivalent(1, &[13, 1]));
        assert!(format_has_snapshot_equivalent(2, &[8, 2]));
        assert!(!format_has_snapshot_equivalent(2, &[13, 2]));
        assert!(format_is_unsupported_handle(14));
        assert!(format_is_unsupported_handle(0x300));
        assert!(!format_is_unsupported_handle(13));
        assert!(!format_is_unsupported_handle(0xc000));
    }
}
