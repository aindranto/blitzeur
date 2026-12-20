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
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
        GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
        QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindow,
        SetForegroundWindow,
    };

    use super::{
        ClipboardData, MAX_HISTORY_TEXT_BYTES, MAX_IMAGE_BYTES, MAX_SNAPSHOT_TEXT_BYTES,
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
        Err("Clipboard sedang dipakai aplikasi lain. Coba lagi sebentar.".to_string())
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

    /// Baca isi clipboard: gambar DIB didahulukan bila ada dan tidak
    /// melebihi 10 MB, selain itu teks unicode sampai `max_text_bytes`.
    fn read_clipboard(max_text_bytes: usize) -> Option<ClipboardData> {
        open_clipboard().ok()?;
        let data = unsafe {
            match read_clipboard_bytes(CF_DIB, MAX_IMAGE_BYTES) {
                Some(dib) => Some(ClipboardData::Image(dib)),
                None => read_clipboard_bytes(CF_UNICODETEXT, max_text_bytes)
                    .and_then(|bytes| bytes_to_text(&bytes))
                    .map(ClipboardData::Text),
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

    /// Tulis byte mentah ke clipboard dengan format tertentu, lalu
    /// tandai penanda supresi supaya pencatat melewati tulisan ini.
    fn write_clipboard_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
        unsafe {
            let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))
                .map_err(|_| "Gagal menyiapkan clipboard.".to_string())?;
            let ptr = GlobalLock(hglobal) as *mut u8;
            if ptr.is_null() {
                let _ = GlobalFree(Some(hglobal));
                return Err("Gagal menyiapkan clipboard.".to_string());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(hglobal);

            if let Err(e) = open_clipboard() {
                let _ = GlobalFree(Some(hglobal));
                return Err(e);
            }
            let _ = EmptyClipboard();
            // Sesudah SetClipboardData berhasil, kepemilikan memori
            // pindah ke sistem dan tidak boleh dibebaskan sendiri.
            let result = SetClipboardData(format, Some(HANDLE(hglobal.0)));
            let _ = CloseClipboard();
            if result.is_err() {
                let _ = GlobalFree(Some(hglobal));
                return Err("Gagal menulis ke clipboard.".to_string());
            }
        }
        super::mark_own_write(clipboard_sequence());
        Ok(())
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

    fn write_clipboard_data(data: &ClipboardData) -> Result<(), String> {
        match data {
            ClipboardData::Text(text) => write_clipboard_text(text),
            ClipboardData::Image(dib) => write_clipboard_image(dib),
        }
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
            Err("Windows menolak kiriman tombol tempel.".to_string())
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
            return Err("Jendela tujuan sudah tertutup sebelum isi ditempel.".to_string());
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
                Err("Penempelan melebihi 2 detik dan dihentikan. Coba lagi, atau salin ke clipboard.".to_string())
            } else {
                Ok(())
            }
        };

        let target_hwnd = check_target(target)?;

        // Snapshot clipboard lama: teks atau gambar DIB (maks 10 MB).
        // Format lain (file, HTML, dan sebagainya) tidak dipulihkan;
        // sesudah tempel clipboard berisi isi yang ditempel.
        let old = read_clipboard(MAX_SNAPSHOT_TEXT_BYTES);
        write_clipboard_data(data)?;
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
            if let Some(old) = old {
                // Pulihkan clipboard lama. Penulisan pemulihan ini
                // juga ditandai supresi, jadi isi lama yang pulih
                // tidak tercatat sebagai riwayat baru.
                let _ = write_clipboard_data(&old);
            }
        }
        Ok(())
    }

    pub fn paste_text(target: Option<isize>, text: &str) -> Result<(), String> {
        paste_data(target, &ClipboardData::Text(text.to_string()))
    }

    pub fn paste_image(target: Option<isize>, dib: &[u8]) -> Result<(), String> {
        paste_data(target, &ClipboardData::Image(dib.to_vec()))
    }
}

#[cfg(windows)]
pub use win::{
    clipboard_owner_app, clipboard_sequence, cursor_pos, foreground_hwnd, paste_image,
    paste_text, read_clipboard_data, window_center, write_clipboard_image, write_clipboard_text,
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
pub fn write_clipboard_text(_text: &str) -> Result<(), String> {
    Err("Clipboard hanya didukung di Windows pada versi ini.".to_string())
}

#[cfg(not(windows))]
pub fn write_clipboard_image(_dib: &[u8]) -> Result<(), String> {
    Err("Clipboard hanya didukung di Windows pada versi ini.".to_string())
}

#[cfg(not(windows))]
pub fn paste_text(_target: Option<isize>, _text: &str) -> Result<(), String> {
    Err("Penempelan hanya didukung di Windows pada versi ini.".to_string())
}

#[cfg(not(windows))]
pub fn paste_image(_target: Option<isize>, _dib: &[u8]) -> Result<(), String> {
    Err("Penempelan hanya didukung di Windows pada versi ini.".to_string())
}

#[cfg(test)]
mod tests {
    use super::{mark_own_write, own_write_suppressed, should_restore_clipboard};

    #[test]
    fn restore_only_when_sequence_unchanged() {
        assert!(should_restore_clipboard(42, 42));
        assert!(!should_restore_clipboard(42, 43));
        assert!(!should_restore_clipboard(42, 41));
        assert!(should_restore_clipboard(0, 0));
    }

    #[test]
    fn own_write_suppression_matches_sequence_only() {
        mark_own_write(1234);
        assert!(own_write_suppressed(1234));
        // Salinan pihak lain sesudahnya bernomor urut berbeda.
        assert!(!own_write_suppressed(1235));
        assert!(!own_write_suppressed(0));
    }
}
