//! Mesin tempel Blitzeur (Windows).
//!
//! Alur: periksa jendela tujuan masih ada dan tidak elevated di atas
//! kita, simpan teks clipboard lama, tulis teks templat, kembalikan
//! fokus ke jendela tujuan, kirim Ctrl+V lewat SendInput, lalu
//! pulihkan clipboard lama hanya kalau nomor urut clipboard masih
//! sama dengan yang kita tulis. Tanpa retry otomatis, batas total
//! 2 detik.
//!
//! Keterbatasan yang disengaja di v0.1: clipboard lama hanya disimpan
//! kalau isinya teks unicode. Kalau isinya gambar/file/format lain,
//! sesudah tempel clipboard berisi teks templat (bisa ditempel manual),
//! isi lama tidak dipulihkan.
//!
//! Semua panggilan Win32 lewat crate `windows` 0.62. Nilai format
//! clipboard CF_UNICODETEXT ditulis sebagai konstanta 13 (nilai ABI
//! Win32 yang tetap) supaya tidak perlu fitur Win32_System_Ole.

/// Keputusan pulihkan clipboard, fungsi murni supaya bisa diuji.
/// Pulihkan hanya kalau tidak ada pihak lain yang menulis clipboard
/// sesudah kita (nomor urut tidak berubah).
pub fn should_restore_clipboard(written_seq: u32, current_seq: u32) -> bool {
    written_seq == current_seq
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HWND, POINT};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
        SetForegroundWindow,
    };

    /// CF_UNICODETEXT, nilai tetap dari Win32.
    const CF_UNICODETEXT: u32 = 13;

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

    /// Baca teks unicode dari clipboard. None kalau isinya bukan teks.
    fn read_clipboard_text() -> Option<String> {
        open_clipboard().ok()?;
        let text = unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
                None
            } else {
                match GetClipboardData(CF_UNICODETEXT) {
                    Ok(handle) if !handle.0.is_null() => {
                        let hglobal = windows::Win32::Foundation::HGLOBAL(handle.0);
                        let ptr = GlobalLock(hglobal) as *const u16;
                        if ptr.is_null() {
                            None
                        } else {
                            let mut len = 0usize;
                            while *ptr.add(len) != 0 {
                                len += 1;
                            }
                            let slice = std::slice::from_raw_parts(ptr, len);
                            let value = String::from_utf16_lossy(slice);
                            let _ = GlobalUnlock(hglobal);
                            Some(value)
                        }
                    }
                    _ => None,
                }
            }
        };
        unsafe {
            let _ = CloseClipboard();
        }
        text
    }

    /// Tulis teks unicode ke clipboard.
    pub fn write_clipboard_text(text: &str) -> Result<(), String> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();
        unsafe {
            let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes)
                .map_err(|_| "Gagal menyiapkan clipboard.".to_string())?;
            let ptr = GlobalLock(hglobal) as *mut u16;
            if ptr.is_null() {
                let _ = GlobalFree(Some(hglobal));
                return Err("Gagal menyiapkan clipboard.".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hglobal);

            if let Err(e) = open_clipboard() {
                let _ = GlobalFree(Some(hglobal));
                return Err(e);
            }
            let _ = EmptyClipboard();
            // Sesudah SetClipboardData berhasil, kepemilikan memori
            // pindah ke sistem dan tidak boleh dibebaskan sendiri.
            let result = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hglobal.0)));
            let _ = CloseClipboard();
            if result.is_err() {
                let _ = GlobalFree(Some(hglobal));
                return Err("Gagal menulis ke clipboard.".to_string());
            }
        }
        Ok(())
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

    /// Tempel `text` ke jendela tujuan. Panel harus sudah disembunyikan
    /// oleh pemanggil sebelum fungsi ini jalan.
    pub fn paste_text(target: Option<isize>, text: &str) -> Result<(), String> {
        let started = Instant::now();
        let deadline = Duration::from_millis(2000);
        let check_deadline = |started: Instant| -> Result<(), String> {
            if started.elapsed() > deadline {
                Err("Penempelan melebihi 2 detik dan dihentikan. Coba lagi, atau salin ke clipboard.".to_string())
            } else {
                Ok(())
            }
        };

        let target_hwnd = target.map(hwnd_from);
        if let Some(hwnd) = target_hwnd {
            if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                return Err(
                    "Jendela tujuan sudah tertutup sebelum teks ditempel.".to_string(),
                );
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
        }

        let old_text = read_clipboard_text();
        write_clipboard_text(text)?;
        let written_seq = unsafe { GetClipboardSequenceNumber() };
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

        let current_seq = unsafe { GetClipboardSequenceNumber() };
        if super::should_restore_clipboard(written_seq, current_seq) {
            if let Some(old) = old_text {
                // Clipboard lama teks: pulihkan. Kalau clipboard lama
                // bukan teks, teks templat dibiarkan di clipboard
                // supaya masih bisa ditempel manual.
                let _ = write_clipboard_text(&old);
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::{cursor_pos, foreground_hwnd, paste_text, write_clipboard_text};

#[cfg(not(windows))]
pub fn foreground_hwnd() -> Option<isize> {
    None
}

#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}

#[cfg(not(windows))]
pub fn write_clipboard_text(_text: &str) -> Result<(), String> {
    Err("Clipboard hanya didukung di Windows pada versi ini.".to_string())
}

#[cfg(not(windows))]
pub fn paste_text(_target: Option<isize>, _text: &str) -> Result<(), String> {
    Err("Penempelan hanya didukung di Windows pada versi ini.".to_string())
}

#[cfg(test)]
mod tests {
    use super::should_restore_clipboard;

    #[test]
    fn restore_only_when_sequence_unchanged() {
        assert!(should_restore_clipboard(42, 42));
        assert!(!should_restore_clipboard(42, 43));
        assert!(!should_restore_clipboard(42, 41));
        assert!(should_restore_clipboard(0, 0));
    }
}
