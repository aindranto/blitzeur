//! Pencatat riwayat clipboard dan konversi gambar DIB ke PNG.
//!
//! Pencatat (Windows): jendela message-only menerima
//! WM_CLIPBOARDUPDATE lewat AddClipboardFormatListener, jadi tidak
//! ada polling. Setiap perubahan diperiksa: tulisan Blitzeur sendiri
//! dilewati (penanda supresi di paste.rs), pengaturan jeda/mati
//! dihormati, lalu gambar DIB didahulukan atas teks.
//!
//! Konversi DIB ke PNG ditulis manual tanpa crate baru: PNG dengan
//! blok zlib "stored" (tanpa kompresi), CRC32 dan Adler32 buatan
//! sendiri, base64 manual untuk data URL pratinjau. Ukuran hasil
//! lebih besar dari PNG terkompresi, tapi pratinjau dibatasi lebar
//! 800 px sehingga masih wajar untuk ditampilkan di panel.

use tauri::AppHandle;

#[cfg(windows)]
use tauri::Manager;

#[cfg(windows)]
use crate::{db, lock_db, paste, AppState};
use crate::i18n::tr;

// ---------- DIB: baca header ----------

struct DibInfo {
    width: u32,
    height: u32,
    bit_count: u16,
    top_down: bool,
    pixel_offset: usize,
    row_stride: usize,
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    bytes
        .get(offset..offset + 2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    bytes
        .get(offset..offset + 4)
        .map(|quad| u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

fn read_i32(bytes: &[u8], offset: usize) -> Option<i32> {
    read_u32(bytes, offset).map(|value| value as i32)
}

/// Uraikan header DIB (BITMAPINFOHEADER dan turunannya, atau
/// BITMAPCOREHEADER lama). Hanya 24/32 bpp tanpa kompresi atau
/// BI_BITFIELDS yang didukung untuk pratinjau; format lain tetap
/// bisa ditempel kembali apa adanya dari riwayat.
fn parse_dib(dib: &[u8]) -> Result<DibInfo, String> {
    let header_size = read_u32(dib, 0).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))? as usize;
    let (width, height, bit_count, top_down, pixel_offset) = if header_size == 12 {
        // BITMAPCOREHEADER: lebar/tinggi u16, selalu bottom-up.
        let width = read_u16(dib, 4).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))? as i64;
        let height = read_u16(dib, 6).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))? as i64;
        let bit_count = read_u16(dib, 10).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))?;
        (width, height, bit_count, false, header_size)
    } else if header_size >= 40 {
        let width = read_i32(dib, 4).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))? as i64;
        let raw_height = read_i32(dib, 8).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))? as i64;
        let bit_count = read_u16(dib, 14).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))?;
        let compression = read_u32(dib, 16).ok_or(tr("Data gambar tidak lengkap.", "The image data is incomplete."))?;
        // BI_RGB = 0, BI_BITFIELDS = 3. Selain itu (RLE dan kawan
        // kawan) tidak diuraikan untuk pratinjau.
        if compression != 0 && compression != 3 {
            return Err(tr("Format gambar ini tidak bisa dipratinjau.", "This image format cannot be previewed.").to_string());
        }
        let colors_used = read_u32(dib, 32).unwrap_or(0) as usize;
        let mut offset = header_size + colors_used * 4;
        // Masker bitfields berada sesudah header 40 byte; pada header
        // yang lebih besar (V4/V5) masker sudah di dalam header.
        if compression == 3 && header_size == 40 {
            offset += 12;
        }
        (
            width,
            raw_height.abs(),
            bit_count,
            raw_height < 0,
            offset,
        )
    } else {
        return Err(tr("Format gambar ini tidak bisa dipratinjau.", "This image format cannot be previewed.").to_string());
    };

    if width <= 0 || height <= 0 || width > 20_000 || height > 20_000 {
        return Err(tr("Ukuran gambar tidak wajar.", "The image size is unreasonable.").to_string());
    }
    if bit_count != 24 && bit_count != 32 {
        return Err(tr("Format gambar ini tidak bisa dipratinjau.", "This image format cannot be previewed.").to_string());
    }
    let width = width as u32;
    let height = height as u32;
    // Baris DIB diratakan ke kelipatan 4 byte.
    let row_stride = ((width as usize * bit_count as usize + 31) / 32) * 4;
    let needed = pixel_offset
        .checked_add(row_stride.saturating_mul(height as usize))
        .ok_or(tr("Ukuran gambar tidak wajar.", "The image size is unreasonable."))?;
    if dib.len() < needed {
        return Err(tr("Data gambar tidak lengkap.", "The image data is incomplete.").to_string());
    }
    Ok(DibInfo {
        width,
        height,
        bit_count,
        top_down,
        pixel_offset,
        row_stride,
    })
}

/// Dimensi gambar DIB bila headernya bisa dibaca.
pub fn dib_dimensions(dib: &[u8]) -> Option<(i64, i64)> {
    parse_dib(dib)
        .ok()
        .map(|info| (info.width as i64, info.height as i64))
}

// ---------- DIB ke PNG ----------

fn crc32(bytes: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut value = i as u32;
        for _ in 0..8 {
            value = if value & 1 != 0 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
        }
        *entry = value;
    }
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc = table[((crc ^ byte as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffff_ffff
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for chunk in bytes.chunks(5552) {
        for &byte in chunk {
            a += byte as u32;
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

/// Bungkus data mentah menjadi aliran zlib berisi blok stored
/// (tanpa kompresi), masing-masing maks 65535 byte.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65535 * 5 + 11);
    out.extend_from_slice(&[0x78, 0x01]);
    if data.is_empty() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    } else {
        let mut chunks = data.chunks(65535).peekable();
        while let Some(chunk) = chunks.next() {
            let last = chunks.peek().is_none();
            out.push(if last { 1 } else { 0 });
            let len = chunk.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

/// Ubah DIB menjadi PNG RGBA, diskalakan nearest-neighbor sampai
/// lebarnya tidak melebihi `max_width` (tidak pernah diperbesar).
pub fn dib_to_png(dib: &[u8], max_width: u32) -> Result<Vec<u8>, String> {
    let info = parse_dib(dib)?;
    let bytes_per_pixel = (info.bit_count / 8) as usize;

    // Screenshot sering menulis alpha 0 di semua piksel padahal
    // gambarnya buram. Kalau tidak ada satu pun alpha bukan nol,
    // anggap seluruh gambar buram supaya pratinjau tidak transparan.
    let mut any_alpha = false;
    if info.bit_count == 32 {
        'scan: for row in 0..info.height as usize {
            let row_start = info.pixel_offset + row * info.row_stride;
            for col in 0..info.width as usize {
                if dib[row_start + col * 4 + 3] != 0 {
                    any_alpha = true;
                    break 'scan;
                }
            }
        }
    }

    let out_width = info.width.min(max_width.max(1));
    let out_height = if out_width == info.width {
        info.height
    } else {
        ((info.height as u64 * out_width as u64 + info.width as u64 / 2) / info.width as u64)
            .max(1) as u32
    };

    // Scanline PNG: byte filter 0 lalu piksel RGBA, baris atas dulu.
    let mut raw = Vec::with_capacity((out_width as usize * 4 + 1) * out_height as usize);
    for out_row in 0..out_height {
        raw.push(0);
        let src_row_from_top = (out_row as u64 * info.height as u64 / out_height as u64) as usize;
        let src_row = if info.top_down {
            src_row_from_top
        } else {
            info.height as usize - 1 - src_row_from_top
        };
        let row_start = info.pixel_offset + src_row * info.row_stride;
        for out_col in 0..out_width {
            let src_col = (out_col as u64 * info.width as u64 / out_width as u64) as usize;
            let px = row_start + src_col * bytes_per_pixel;
            // Urutan DIB: B, G, R, (A).
            let blue = dib[px];
            let green = dib[px + 1];
            let red = dib[px + 2];
            let alpha = if info.bit_count == 32 && any_alpha {
                dib[px + 3]
            } else {
                255
            };
            raw.extend_from_slice(&[red, green, blue, alpha]);
        }
    }

    let mut png = Vec::new();
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&out_width.to_be_bytes());
    ihdr.extend_from_slice(&out_height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bit, RGBA
    png_chunk(&mut png, b"IHDR", &ihdr);
    png_chunk(&mut png, b"IDAT", &zlib_stored(&raw));
    png_chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) as usize & 63] as char);
        out.push(TABLE[(triple >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Data URL PNG untuk pratinjau gambar riwayat, lebar maks 800.
pub fn dib_to_png_data_url(dib: &[u8]) -> Result<String, String> {
    let png = dib_to_png(dib, 800)?;
    Ok(format!("data:image/png;base64,{}", base64_encode(&png)))
}

// ---------- pencatat clipboard ----------

/// Tangani satu perubahan clipboard. Dipanggil dari thread pencatat
/// (Windows) saja.
#[cfg(windows)]
fn handle_clipboard_update(app: &AppHandle) {
    // Tulisan Blitzeur sendiri (tempel, salin, pemulihan) dilewati.
    if paste::own_write_suppressed(paste::clipboard_sequence()) {
        return;
    }
    // Cek pengaturan dulu dengan lock singkat, supaya membaca
    // clipboard tidak sambil memegang lock database.
    {
        let state = app.state::<AppState>();
        let db = lock_db(&state);
        if !db::history_recording_enabled(&db) {
            return;
        }
    }
    // Penanda, pemilik, isi, nomor urut dalam satu kali buka:
    // tidak ada celah balapan cek-lalu-baca.
    let Some((content, source_app)) = paste::read_history_clipboard() else {
        return;
    };
    let state = app.state::<AppState>();
    let db = lock_db(&state);
    // Cek ulang di bawah lock yang sama dengan insert. Jeda atau
    // matikan yang terjadi selama clipboard dibaca menutup celah
    // satu salinan tercatat sesudah pengguna menghentikannya.
    if !db::history_recording_enabled(&db) {
        return;
    }
    match content {
        paste::ClipboardData::Text(text) => {
            if !text.trim().is_empty() {
                let _ = db::insert_history_text(&db, &text, source_app.as_deref());
            }
        }
        paste::ClipboardData::Image(dib) => {
            let (width, height) = match dib_dimensions(&dib) {
                Some((w, h)) => (Some(w), Some(h)),
                None => (None, None),
            };
            let _ = db::insert_history_image(&db, &dib, source_app.as_deref(), width, height);
        }
    }
}

#[cfg(windows)]
mod watcher {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use tauri::AppHandle;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::HBRUSH;
    use windows::Win32::System::DataExchange::{
        AddClipboardFormatListener, RemoveClipboardFormatListener,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        RegisterClassW, TranslateMessage, HCURSOR, HICON, HMENU, MSG, WINDOW_EX_STYLE,
        WINDOW_STYLE, WNDCLASSW, WNDCLASS_STYLES,
    };

    /// WM_CLIPBOARDUPDATE, nilai tetap dari Win32.
    const WM_CLIPBOARDUPDATE: u32 = 0x031d;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_CLIPBOARDUPDATE {
            if let Some(app) = APP.get() {
                super::handle_clipboard_update(app);
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }

    pub fn start(app: AppHandle) {
        if APP.set(app).is_err() {
            return; // Pencatat sudah jalan.
        }
        std::thread::spawn(run);
    }

    fn run() {
        unsafe {
            let class_name: Vec<u16> = "BlitzeurClipboardWatcher"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let instance = GetModuleHandleW(None)
                .map(|module| HINSTANCE(module.0))
                .unwrap_or_default();
            let class = WNDCLASSW {
                style: WNDCLASS_STYLES(0),
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: HICON::default(),
                hCursor: HCURSOR::default(),
                hbrBackground: HBRUSH::default(),
                lpszMenuName: PCWSTR::null(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
            };
            if RegisterClassW(&class) == 0 {
                return;
            }
            // HWND_MESSAGE (-3): jendela message-only, tidak terlihat
            // dan tidak menerima input, hanya pesan.
            let message_parent = HWND(-3isize as *mut c_void);
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(message_parent),
                None::<HMENU>,
                Some(instance),
                None::<*const c_void>,
            );
            let Ok(window) = window else {
                return;
            };
            if AddClipboardFormatListener(window).is_err() {
                let _ = DestroyWindow(window);
                return;
            }
            // Loop pesan thread pencatat. Aplikasi keluar lewat
            // app.exit, jadi loop ini praktis berjalan sampai proses
            // mati; pembersihan di bawah untuk kelengkapan bila loop
            // berhenti karena WM_QUIT atau error.
            let mut message = MSG {
                hwnd: HWND::default(),
                message: 0,
                wParam: WPARAM(0),
                lParam: LPARAM(0),
                time: 0,
                pt: POINT { x: 0, y: 0 },
            };
            loop {
                let result = GetMessageW(&mut message, None, 0, 0);
                if result.0 <= 0 {
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let _ = RemoveClipboardFormatListener(window);
            let _ = DestroyWindow(window);
        }
    }
}

/// Mulai pencatat riwayat clipboard. Di luar Windows tidak melakukan
/// apa-apa (riwayat hanya terisi di Windows pada versi ini).
#[cfg(windows)]
pub fn start_clipboard_watcher(app: AppHandle) {
    watcher::start(app);
}

#[cfg(not(windows))]
pub fn start_clipboard_watcher(_app: AppHandle) {}

#[cfg(test)]
mod tests {
    use super::{base64_encode, dib_dimensions, dib_to_png, dib_to_png_data_url};

    /// Buat DIB 32bpp dari piksel RGBA urutan baris atas dulu.
    /// `top_down` false berarti tinggi positif (baris bawah dulu),
    /// seperti screenshot Windows pada umumnya.
    fn make_dib32(width: u32, height: u32, top_down: bool, pixels_rgba: &[[u8; 4]]) -> Vec<u8> {
        assert_eq!(pixels_rgba.len(), (width * height) as usize);
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
        dib.extend_from_slice(&(width as i32).to_le_bytes());
        let signed_height = if top_down {
            -(height as i32)
        } else {
            height as i32
        };
        dib.extend_from_slice(&signed_height.to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes()); // planes
        dib.extend_from_slice(&32u16.to_le_bytes()); // bit count
        dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib.extend_from_slice(&0u32.to_le_bytes()); // size image
        dib.extend_from_slice(&[0u8; 16]); // resolusi + warna dipakai/penting
        let rows: Vec<u32> = if top_down {
            (0..height).collect()
        } else {
            (0..height).rev().collect()
        };
        for row in rows {
            for col in 0..width {
                let [r, g, b, a] = pixels_rgba[(row * width + col) as usize];
                dib.extend_from_slice(&[b, g, r, a]);
            }
        }
        dib
    }

    /// Baca scanline mentah dari PNG buatan kita (zlib stored).
    fn png_raw_scanlines(png: &[u8]) -> Vec<u8> {
        assert_eq!(&png[0..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        let mut offset = 8;
        let mut idat = Vec::new();
        while offset + 8 <= png.len() {
            let len = u32::from_be_bytes([
                png[offset],
                png[offset + 1],
                png[offset + 2],
                png[offset + 3],
            ]) as usize;
            let kind = &png[offset + 4..offset + 8];
            if kind == b"IDAT" {
                idat.extend_from_slice(&png[offset + 8..offset + 8 + len]);
            }
            offset += 8 + len + 4;
        }
        assert_eq!(&idat[0..2], &[0x78, 0x01]);
        let mut raw = Vec::new();
        let mut pos = 2;
        loop {
            let last = idat[pos] == 1;
            let len = u16::from_le_bytes([idat[pos + 1], idat[pos + 2]]) as usize;
            raw.extend_from_slice(&idat[pos + 5..pos + 5 + len]);
            pos += 5 + len;
            if last {
                break;
            }
        }
        raw
    }

    fn png_dimensions(png: &[u8]) -> (u32, u32) {
        // IHDR selalu chunk pertama: panjang 13, lalu "IHDR",
        // lebar dan tinggi big-endian.
        assert_eq!(&png[12..16], b"IHDR");
        let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        (width, height)
    }

    #[test]
    fn dib_bottom_up_to_png_pixels() {
        // Baris atas: merah, hijau. Baris bawah: biru, putih.
        // Alpha 0 semua, seperti screenshot: PNG harus buram.
        let pixels = [
            [255, 0, 0, 0],
            [0, 255, 0, 0],
            [0, 0, 255, 0],
            [255, 255, 255, 0],
        ];
        let dib = make_dib32(2, 2, false, &pixels);
        assert_eq!(dib_dimensions(&dib), Some((2, 2)));
        let png = dib_to_png(&dib, 800).expect("png");
        assert_eq!(png_dimensions(&png), (2, 2));
        let raw = png_raw_scanlines(&png);
        assert_eq!(
            raw,
            vec![
                0, 255, 0, 0, 255, 0, 255, 0, 255, // baris atas
                0, 0, 0, 255, 255, 255, 255, 255, 255, // baris bawah
            ]
        );
    }

    #[test]
    fn dib_top_down_to_png_pixels() {
        let pixels = [[10, 20, 30, 40], [50, 60, 70, 80]];
        let dib = make_dib32(2, 1, true, &pixels);
        let png = dib_to_png(&dib, 800).expect("png");
        assert_eq!(png_dimensions(&png), (2, 1));
        // Alpha bukan nol dipertahankan.
        assert_eq!(
            png_raw_scanlines(&png),
            vec![0, 10, 20, 30, 40, 50, 60, 70, 80]
        );
    }

    #[test]
    fn dib_downscale_to_max_width() {
        let pixels = vec![[1, 2, 3, 255]; 1600 * 4];
        let dib = make_dib32(1600, 4, false, &pixels);
        let png = dib_to_png(&dib, 800).expect("png");
        assert_eq!(png_dimensions(&png), (800, 2));
        let url = dib_to_png_data_url(&dib).expect("data url");
        assert!(url.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn dib_invalid_rejected() {
        assert!(dib_to_png(&[], 800).is_err());
        assert!(dib_to_png(&[0u8; 10], 800).is_err());
        let mut dib = make_dib32(2, 2, false, &[[0, 0, 0, 0]; 4]);
        dib.truncate(50); // piksel tidak lengkap
        assert!(dib_to_png(&dib, 800).is_err());
        assert_eq!(dib_dimensions(&[]), None);
    }

    #[test]
    fn base64_known_values() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}
