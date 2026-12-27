//! Mesin makro templat Blitzeur.
//!
//! Sintaks `%Nama(isi)%`, kurung berpasangan, boleh bersarang dan
//! multiline (untuk List). Nama peka huruf untuk ExTime, List,
//! RandomFromList, RandomNumber, Env, Remark; tidak peka huruf untuk
//! Control, Print, Open, Clip, ClipAsPlainText. Makro tak dikenal
//! dibiarkan apa adanya dan dicatat namanya untuk pratinjau.
//!
//! Hasil olahan adalah urutan segmen: teks (ditempel lewat clipboard),
//! Print (diketik), Control (tombol/jeda), Open (buka target). List
//! yang belum dipilih menghentikan olahan dengan `ExpandError::NeedChoice`
//! berisi pilihan yang sudah diolah untuk ditampilkan panel; pemanggil
//! mengulang olahan dengan pilihan yang bertambah. Konteks (waktu,
//! clipboard, riwayat, benih acak) dibekukan pemanggil supaya olahan
//! ulang selama memilih menghasilkan nilai yang sama.

use serde::Serialize;

use crate::i18n::Language;

/// Kedalaman sarang maksimum. Lewat ini makro dibiarkan apa adanya.
pub const MAX_DEPTH: usize = 8;
/// Batas satu jeda Control.
pub const MAX_DELAY_MS: u64 = 5_000;
/// Batas total jeda Control dalam satu templat.
pub const MAX_TOTAL_DELAY_MS: u64 = 10_000;

/// Waktu lokal sederhana, tanpa crate tanggal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Konteks beku untuk satu kali olahan templat.
#[derive(Debug, Clone)]
pub struct MacroContext {
    pub now: DateTime,
    /// Offset zona waktu dalam menit ke timur UTC, mis. WIB = 420.
    pub tz_offset_minutes: Option<i32>,
    /// Clipboard teks pengguna sebelum tempel dimulai. Kosong bila
    /// clipboard bertanda sensitif: isinya tidak dibaca.
    pub clip_current: String,
    /// Clipboard sekarang bertanda sensitif atau tidak bisa
    /// dipastikan aman. %Clip()% berhenti, tidak menempel kosong.
    pub clip_sensitive: bool,
    /// Riwayat teks, terbaru dulu, untuk %Clip(x)%.
    pub clip_history: Vec<String>,
    /// Benih acak; sama selama satu alur pilih/konfirmasi.
    pub seed: u64,
    /// Bahasa nama hari/bulan dan penanda pratinjau.
    pub language: Language,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlAction {
    /// Tombol dengan modifier (kode VK), mis. Ctrl+V.
    Key { mods: Vec<u16>, vk: u16 },
    Delay(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    Print(String),
    Control(Vec<ControlAction>),
    /// Target Open dan asal-usulnya. derived=true bila target
    /// mengandung hasil %Clip% atau %Env% di sarang mana pun,
    /// termasuk lewat pilihan List yang terpilih.
    Open { target: String, derived: bool },
}

#[derive(Debug, Clone, Default)]
pub struct Expansion {
    pub segments: Vec<Segment>,
    pub unknown: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpandError {
    /// List berikutnya menunggu pilihan; isinya pilihan terolah.
    NeedChoice(Vec<String>),
    /// Olahan dihentikan demi keamanan, pesan siap tampil.
    Blocked(String),
}

/// Periksa target Open sebelum prompt dan sebelum jalan.
/// Target literal dari templat tetap boleh program atau berkas.
/// Target turunan Clip/Env hanya http, https, atau mailto.
pub fn validate_open_target(target: &str, derived: bool, language: Language) -> Result<(), String> {
    if !derived {
        return Ok(());
    }
    let blocked = || {
        if language.is_english() {
            "The Open target came from Clip or Env, so only http, https, or mailto links are allowed. Nothing was opened.".to_string()
        } else {
            "Target Open berasal dari Clip atau Env, jadi hanya tautan http, https, atau mailto yang boleh dibuka. Tidak ada yang dibuka.".to_string()
        }
    };
    if target.is_empty()
        || target.chars().any(|c| c.is_whitespace() || c.is_control())
        || target.starts_with("\\\\")
        || target.contains('\\')
    {
        return Err(blocked());
    }
    let Some((scheme, rest)) = target.split_once(':') else {
        return Err(blocked());
    };
    let mut chars = scheme.chars();
    if scheme.is_empty()
        || !chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Err(blocked());
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => {
            let Some(authority_and_path) = rest.strip_prefix("//") else {
                return Err(blocked());
            };
            let authority = authority_and_path.split(['/', '?', '#']).next().unwrap_or("");
            if authority.is_empty() || authority.contains('@') {
                return Err(blocked());
            }
            Ok(())
        }
        "mailto" => {
            let address = rest.split('?').next().unwrap_or("");
            if address.is_empty() || !address.contains('@') {
                return Err(blocked());
            }
            Ok(())
        }
        _ => Err(blocked()),
    }
}

/// Pratinjau hasil olahan untuk panel dan editor.
#[derive(Debug, Clone, Serialize)]
pub struct MacroPreview {
    pub text: String,
    pub unknown: Vec<String>,
    pub has_list: bool,
    pub open_targets: Vec<String>,
}

// ---------- kalender ----------

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Hari sejak 1970-01-01 (algoritma civil Howard Hinnant).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y } as i32;
    (year, month, day)
}

impl DateTime {
    /// Hari dalam minggu, 0 = Minggu.
    pub fn weekday_sun0(&self) -> u32 {
        // 1970-01-01 adalah Kamis (4).
        (days_from_civil(self.year, self.month, self.day) + 4).rem_euclid(7) as u32
    }

    /// Hari ke-berapa dalam tahun, mulai 1.
    pub fn day_of_year(&self) -> u32 {
        let mut total = self.day;
        for month in 1..self.month {
            total += days_in_month(self.year, month);
        }
        total
    }

    pub fn shifted_days(&self, days: i64) -> DateTime {
        let (year, month, day) =
            civil_from_days(days_from_civil(self.year, self.month, self.day) + days);
        DateTime {
            year,
            month,
            day,
            ..*self
        }
    }
}

const WEEKDAYS_FULL: [&str; 7] = [
    "Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu",
];
const WEEKDAYS_SHORT: [&str; 7] = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"];
const MONTHS_FULL: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];
const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];
const WEEKDAYS_FULL_EN: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];
const WEEKDAYS_SHORT_EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS_FULL_EN: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];
const MONTHS_SHORT_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn tz_label(offset_minutes: Option<i32>) -> String {
    match offset_minutes {
        Some(420) => "WIB".to_string(),
        Some(480) => "WITA".to_string(),
        Some(540) => "WIT".to_string(),
        Some(offset) => {
            let sign = if offset < 0 { '-' } else { '+' };
            let abs = offset.abs();
            format!("UTC{sign}{:02}:{:02}", abs / 60, abs % 60)
        }
        None => String::new(),
    }
}

/// Uraikan awalan geser hari `+Nd;` / `+-Nd;` / `-Nd;`.
/// Mengembalikan (geser, sisa format).
fn parse_day_shift(format: &str) -> (i64, &str) {
    let bytes = format.as_bytes();
    if bytes.is_empty() || (bytes[0] != b'+' && bytes[0] != b'-') {
        return (0, format);
    }
    let mut i = 1;
    let mut negative = bytes[0] == b'-';
    if i < bytes.len() && bytes[i] == b'-' {
        negative = true;
        i += 1;
    }
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if start == i || i >= bytes.len() || bytes[i] != b'd' {
        return (0, format);
    }
    if i + 1 >= bytes.len() || bytes[i + 1] != b';' {
        return (0, format);
    }
    let Ok(days) = format[start..i].parse::<i64>() else {
        return (0, format);
    };
    let days = days.min(36500);
    (if negative { -days } else { days }, &format[i + 2..])
}

/// Format satu %ExTime(...)%. Fungsi murni.
pub fn format_extime(
    body: &str,
    now: DateTime,
    tz_offset_minutes: Option<i32>,
    language: Language,
) -> String {
    let (shift, format) = parse_day_shift(body);
    let dt = now.shifted_days(shift);
    let wday = dt.weekday_sun0();
    let yday0 = dt.day_of_year() - 1;
    let week_u = (yday0 as i64 - wday as i64 + 7) / 7;
    let wday_mon0 = (wday + 6) % 7;
    let week_w = (yday0 as i64 - wday_mon0 as i64 + 7) / 7;
    let hour12 = match dt.hour % 12 {
        0 => 12,
        h => h,
    };

    let mut out = String::new();
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'#') {
            chars.next();
            out.push('#');
            continue;
        }
        if c != '#' {
            out.push(c);
            continue;
        }
        let Some(code) = chars.next() else {
            out.push('#');
            break;
        };
        match code {
            '#' => out.push('%'),
            'a' => out.push_str(if language.is_english() { WEEKDAYS_SHORT_EN[wday as usize] } else { WEEKDAYS_SHORT[wday as usize] }),
            'A' => out.push_str(if language.is_english() { WEEKDAYS_FULL_EN[wday as usize] } else { WEEKDAYS_FULL[wday as usize] }),
            'b' => out.push_str(if language.is_english() { MONTHS_SHORT_EN[(dt.month - 1) as usize] } else { MONTHS_SHORT[(dt.month - 1) as usize] }),
            'B' => out.push_str(if language.is_english() { MONTHS_FULL_EN[(dt.month - 1) as usize] } else { MONTHS_FULL[(dt.month - 1) as usize] }),
            'c' => out.push_str(&format!(
                "{:02}/{:02}/{:04} {:02}:{:02}:{:02}",
                dt.day, dt.month, dt.year, dt.hour, dt.minute, dt.second
            )),
            'd' => out.push_str(&format!("{:02}", dt.day)),
            'H' => out.push_str(&format!("{:02}", dt.hour)),
            'I' => out.push_str(&format!("{:02}", hour12)),
            'j' => out.push_str(&format!("{:03}", dt.day_of_year())),
            'm' => out.push_str(&format!("{:02}", dt.month)),
            'M' => out.push_str(&format!("{:02}", dt.minute)),
            'p' => out.push_str(if dt.hour < 12 { "AM" } else { "PM" }),
            'S' => out.push_str(&format!("{:02}", dt.second)),
            'U' => out.push_str(&format!("{:02}", week_u)),
            'W' => out.push_str(&format!("{:02}", week_w)),
            'w' => out.push_str(&wday.to_string()),
            'x' => out.push_str(&format!("{:02}/{:02}/{:04}", dt.day, dt.month, dt.year)),
            'X' => out.push_str(&format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)),
            'y' => out.push_str(&format!("{:02}", dt.year.rem_euclid(100))),
            'Y' => out.push_str(&format!("{:04}", dt.year)),
            'z' | 'Z' => out.push_str(&tz_label(tz_offset_minutes)),
            other => {
                out.push('#');
                out.push(other);
            }
        }
    }
    out.replace("!*!", "#")
}

// ---------- acak ----------

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        // xorshift64*, cukup untuk pilihan acak templat.
        let mut x = if self.0 == 0 { 0x9E37_79B9_7F4A_7C15 } else { self.0 };
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Angka dalam [0, n).
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }
}

// ---------- parser ----------

struct MacroCall<'a> {
    name: &'a str,
    body: &'a str,
    /// Seluruh teks makro termasuk %...%.
    raw: &'a str,
    /// Byte sesudah makro.
    end: usize,
}

/// Kenali makro yang mulai di byte `start` (harus '%'). None bila
/// bukan bentuk %Nama(...)% dengan kurung berpasangan.
fn parse_call(input: &str, start: usize) -> Option<MacroCall<'_>> {
    let bytes = input.as_bytes();
    if bytes.get(start) != Some(&b'%') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == start + 1 || bytes.get(i) != Some(&b'(') {
        return None;
    }
    let name = &input[start + 1..i];
    let body_start = i + 1;
    let mut depth = 1usize;
    let mut j = body_start;
    while j < bytes.len() {
        match bytes[j] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    if depth != 0 || bytes.get(j + 1) != Some(&b'%') {
        return None;
    }
    Some(MacroCall {
        name,
        body: &input[body_start..j],
        raw: &input[start..j + 2],
        end: j + 2,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MacroKind {
    ExTime,
    List,
    RandomFromList,
    RandomNumber,
    Env,
    Remark,
    Control,
    Print,
    Open,
    Clip,
    Unknown,
}

fn classify(name: &str) -> MacroKind {
    match name {
        "ExTime" => MacroKind::ExTime,
        "List" => MacroKind::List,
        "RandomFromList" => MacroKind::RandomFromList,
        "RandomNumber" => MacroKind::RandomNumber,
        "Env" => MacroKind::Env,
        "Remark" => MacroKind::Remark,
        _ => match name.to_ascii_lowercase().as_str() {
            "control" => MacroKind::Control,
            "print" => MacroKind::Print,
            "open" => MacroKind::Open,
            "clip" | "clipasplaintext" => MacroKind::Clip,
            _ => MacroKind::Unknown,
        },
    }
}

/// Baris pilihan List/RandomFromList. Baris kosong di awal dan akhir
/// (dari penulisan multiline) dibuang; baris kosong di tengah tetap.
fn list_options(body: &str) -> Vec<&str> {
    let lines: Vec<&str> = body.lines().map(|l| l.trim_end_matches('\r')).collect();
    let start = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|l| !l.trim().is_empty())
        .map(|i| i + 1)
        .unwrap_or(start);
    lines[start..end].to_vec()
}

/// Target %Open% dari isi makro: bentuk lama
/// `target|verb|...|detik` diambil targetnya saja.
pub fn open_target(expanded_body: &str) -> String {
    expanded_body
        .split('|')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('"')
        .to_string()
}

// ---------- Control ----------

/// Kode VK untuk nama tombol. None bila tidak dikenal.
pub fn vk_code(name: &str) -> Option<u16> {
    let upper = name.trim().to_ascii_uppercase();
    let code = match upper.as_str() {
        "TAB" => 0x09,
        "ENTER" | "RETURN" => 0x0D,
        "ESC" | "ESCAPE" => 0x1B,
        "SPACE" | "SPASI" => 0x20,
        "BACKSPACE" | "BACK" => 0x08,
        "DELETE" | "DEL" => 0x2E,
        "INSERT" | "INS" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "UP" | "ARROWUP" => 0x26,
        "DOWN" | "ARROWDOWN" => 0x28,
        "LEFT" | "ARROWLEFT" => 0x25,
        "RIGHT" | "ARROWRIGHT" => 0x27,
        "PRINTSCREEN" | "PRTSC" => 0x2C,
        "CAPSLOCK" => 0x14,
        "NUMLOCK" => 0x90,
        "SCROLLLOCK" => 0x91,
        "PAUSE" => 0x13,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        _ => {
            let mut chars = upper.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => c as u16,
                _ => return None,
            }
        }
    };
    Some(code)
}

fn modifier_vk(name: &str) -> Option<u16> {
    match name.trim().to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(0x11),
        "alt" => Some(0x12),
        "shift" => Some(0x10),
        "win" | "super" | "meta" => Some(0x5B),
        _ => None,
    }
}

/// Uraikan isi %Control(...)%. Token dipisah spasi, titik koma, atau
/// baris baru. Satu token: `@ms` jeda, atau kombinasi
/// `ctrl_alt_tombol` / `ctrl+tombol`, dan bentuk lama
/// `@1000_ctrl_v` (jeda lalu tombol dalam satu token). Jeda dijepit
/// per jeda dan total. Mengembalikan aksi dan token tak dikenal.
pub fn parse_control(body: &str) -> (Vec<ControlAction>, Vec<String>) {
    let mut actions = Vec::new();
    let mut unknown = Vec::new();
    let mut total_delay: u64 = 0;
    let mut push_delay = |ms: u64, actions: &mut Vec<ControlAction>| {
        let capped = ms.min(MAX_DELAY_MS).min(MAX_TOTAL_DELAY_MS - total_delay);
        if capped > 0 {
            total_delay += capped;
            actions.push(ControlAction::Delay(capped));
        }
    };
    for token in body.split(|c: char| c.is_whitespace() || c == ';' || c == ',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        // Pisah bagian dengan _ atau +, tetapi @ms boleh menempel di depan.
        let parts: Vec<&str> = token.split(['_', '+']).filter(|p| !p.is_empty()).collect();
        let mut mods: Vec<u16> = Vec::new();
        let mut key: Option<u16> = None;
        let mut bad = false;
        for part in parts {
            if let Some(ms) = part.strip_prefix('@') {
                match ms.parse::<u64>() {
                    Ok(ms) => push_delay(ms, &mut actions),
                    Err(_) => bad = true,
                }
            } else if let Some(vk) = modifier_vk(part) {
                if !mods.contains(&vk) {
                    mods.push(vk);
                }
            } else if key.is_none() {
                match vk_code(part) {
                    Some(vk) => key = Some(vk),
                    None => bad = true,
                }
            } else {
                bad = true;
            }
        }
        match key {
            Some(vk) => actions.push(ControlAction::Key { mods, vk }),
            None if !mods.is_empty() => bad = true,
            None => {}
        }
        if bad {
            unknown.push(format!("Control:{token}"));
        }
    }
    (actions, unknown)
}

// ---------- olahan ----------

struct Expander<'a> {
    ctx: &'a MacroContext,
    choices: &'a [usize],
    choice_index: usize,
    rng: Rng,
    unknown: Vec<String>,
    /// Mode pratinjau: List tampil sebagai penanda pilihan terolah
    /// dan olahan lanjut, bukan berhenti minta pilihan.
    preview_mode: bool,
}

impl<'a> Expander<'a> {
    fn preview_placeholder(&self, name: &str) -> String {
        if self.ctx.language.is_english() {
            format!("[unknown macro: {name}]")
        } else {
            format!("[makro tidak dikenal: {name}]")
        }
    }

    fn mark_unknown(&mut self, name: &str) {
        let name = name.to_string();
        if !self.unknown.contains(&name) {
            self.unknown.push(name);
        }
    }

    fn push_text(&self, segments: &mut Vec<Segment>, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(Segment::Text(existing)) = segments.last_mut() {
            existing.push_str(text);
        } else {
            segments.push(Segment::Text(text.to_string()));
        }
    }

    /// Olah isi makro menjadi teks polos saja (untuk Print, Open,
    /// pilihan List pada pratinjau). Aksi di dalamnya diratakan
    /// menjadi penanda terbaca, bukan dijalankan.
    fn expand_to_text(&mut self, input: &str, depth: usize) -> Result<(String, bool), ExpandError> {
        let mut segments = Vec::new();
        let derived = self.expand_into(input, depth, &mut segments)?;
        Ok((segments_to_preview_text(&segments, self.ctx.language), derived))
    }

    fn expand_into(
        &mut self,
        input: &str,
        depth: usize,
        segments: &mut Vec<Segment>,
    ) -> Result<bool, ExpandError> {
        let mut derived = false;
        let bytes = input.as_bytes();
        let mut i = 0usize;
        let mut text_start = 0usize;
        while i < bytes.len() {
            if bytes[i] != b'%' {
                i += 1;
                continue;
            }
            let Some(call) = parse_call(input, i) else {
                i += 1;
                continue;
            };
            if depth > MAX_DEPTH {
                i = call.end;
                continue;
            }
            // Teks sebelum makro.
            if text_start < i {
                let text = &input[text_start..i];
                self.push_text(segments, text);
            }
            derived |= self.expand_call(&call, depth, segments)?;
            i = call.end;
            text_start = i;
        }
        if text_start < input.len() {
            let text = &input[text_start..];
            self.push_text(segments, text);
        }
        Ok(derived)
    }

    fn expand_call(
        &mut self,
        call: &MacroCall<'_>,
        depth: usize,
        segments: &mut Vec<Segment>,
    ) -> Result<bool, ExpandError> {
        let mut derived = false;
        match classify(call.name) {
            MacroKind::Unknown => {
                self.mark_unknown(call.name);
                if self.preview_mode {
                    let text = self.preview_placeholder(call.name);
                    self.push_text(segments, &text);
                } else {
                    self.push_text(segments, call.raw);
                }
            }
            MacroKind::ExTime => {
                let text = format_extime(call.body, self.ctx.now, self.ctx.tz_offset_minutes, self.ctx.language);
                self.push_text(segments, &text);
            }
            MacroKind::Remark => {}
            MacroKind::Env => {
                derived = true;
                let value = std::env::var(call.body.trim()).unwrap_or_default();
                if value.is_empty() && self.preview_mode {
                    let text = if self.ctx.language.is_english() {
                        format!("[empty: {}]", call.body.trim())
                    } else {
                        format!("[kosong: {}]", call.body.trim())
                    };
                    self.push_text(segments, &text);
                } else {
                    self.push_text(segments, &value);
                }
            }
            MacroKind::Clip => {
                derived = true;
                let arg = call.body.trim();
                if arg.is_empty() && self.ctx.clip_sensitive {
                    if self.preview_mode {
                        let text = if self.ctx.language.is_english() {
                            "[sensitive clipboard not read]".to_string()
                        } else {
                            "[clipboard sensitif tidak dibaca]".to_string()
                        };
                        self.push_text(segments, &text);
                        return Ok(true);
                    }
                    return Err(ExpandError::Blocked(
                        if self.ctx.language.is_english() {
                            "The current clipboard is marked sensitive, so Clip did not read it. Nothing was pasted.".to_string()
                        } else {
                            "Clipboard sekarang bertanda sensitif, jadi Clip tidak membacanya. Tidak ada yang ditempel.".to_string()
                        },
                    ));
                }
                let value = if arg.is_empty() {
                    self.ctx.clip_current.clone()
                } else {
                    match arg.parse::<usize>() {
                        Ok(x) if x >= 1 => self
                            .ctx
                            .clip_history
                            .get(x - 1)
                            .cloned()
                            .unwrap_or_default(),
                        _ => {
                            self.mark_unknown(call.name);
                            if self.preview_mode {
                                self.preview_placeholder(call.name)
                            } else {
                                String::new()
                            }
                        }
                    }
                };
                if value.is_empty() && self.preview_mode {
                    let text = if self.ctx.language.is_english() {
                        "[clipboard empty]".to_string()
                    } else {
                        "[clipboard kosong]".to_string()
                    };
                    self.push_text(segments, &text);
                } else {
                    self.push_text(segments, &value);
                }
            }
            MacroKind::RandomNumber => {
                let parts: Vec<&str> = call.body.split(',').collect();
                let parsed = if parts.len() == 2 {
                    match (
                        parts[0].trim().parse::<i64>(),
                        parts[1].trim().parse::<i64>(),
                    ) {
                        (Ok(a), Ok(b)) => Some((a.min(b), a.max(b))),
                        _ => None,
                    }
                } else {
                    None
                };
                match parsed {
                    Some((lo, hi)) => {
                        let span = (hi as i128 - lo as i128 + 1) as u64;
                        let value = lo + self.rng.below(span) as i64;
                        self.push_text(segments, &value.to_string());
                    }
                    None => {
                        self.mark_unknown(call.name);
                        if self.preview_mode {
                            let text = self.preview_placeholder(call.name);
                            self.push_text(segments, &text);
                        } else {
                            self.push_text(segments, call.raw);
                        }
                    }
                }
            }
            MacroKind::RandomFromList => {
                let options = list_options(call.body);
                if options.is_empty() {
                    self.mark_unknown(call.name);
                } else {
                    let idx = self.rng.below(options.len() as u64) as usize;
                    let chosen = options[idx].to_string();
                    derived |= self.expand_into(&chosen, depth + 1, segments)?;
                }
            }
            MacroKind::List => {
                let options = list_options(call.body);
                if options.is_empty() {
                    self.mark_unknown(call.name);
                    return Ok(false);
                }
                if self.preview_mode {
                    let saved_rng = self.rng.0;
                    let mut rendered = Vec::new();
                    for option in &options {
                        rendered.push(self.expand_to_text(option, depth + 1)?.0);
                    }
                    self.rng.0 = saved_rng;
                    let text = format!("[Pilihan: {}]", rendered.join(" / "));
                    self.push_text(segments, &text);
                } else if self.choice_index < self.choices.len() {
                    let idx = self.choices[self.choice_index];
                    self.choice_index += 1;
                    let chosen = options[idx.min(options.len() - 1)].to_string();
                    derived |= self.expand_into(&chosen, depth + 1, segments)?;
                } else {
                    // Pilihan ditampilkan terolah, tanpa mengonsumsi
                    // pilihan berikutnya dan tanpa mengubah benih acak
                    // utama lebih dari perlu: pakai salinan rng.
                    let saved_rng = self.rng.0;
                    let mut rendered = Vec::new();
                    let saved_preview = self.preview_mode;
                    self.preview_mode = true;
                    let mut rendered_result = Vec::new();
                    for option in &options {
                        match self.expand_to_text(option, depth + 1) {
                            Ok((text, _)) => rendered_result.push(text),
                            Err(e) => {
                                self.preview_mode = saved_preview;
                                self.rng.0 = saved_rng;
                                return Err(e);
                            }
                        }
                    }
                    rendered = rendered_result;
                    self.preview_mode = saved_preview;
                    self.rng.0 = saved_rng;
                    return Err(ExpandError::NeedChoice(rendered));
                }
            }
            MacroKind::Print => {
                let (text, text_derived) = self.expand_to_text(call.body, depth + 1)?;
                derived |= text_derived;
                if !text.is_empty() {
                    segments.push(Segment::Print(text));
                }
            }
            MacroKind::Control => {
                let (actions, unknown) = parse_control(call.body);
                for name in unknown {
                    self.mark_unknown(&name);
                }
                if !actions.is_empty() {
                    segments.push(Segment::Control(actions));
                }
            }
            MacroKind::Open => {
                let (expanded, target_derived) = self.expand_to_text(call.body, depth + 1)?;
                derived |= target_derived;
                let target = open_target(&expanded);
                if target.is_empty() {
                    self.mark_unknown(call.name);
                } else {
                    segments.push(Segment::Open { target, derived: target_derived });
                }
            }
        }
        Ok(derived)
    }
}

/// Olah templat menjadi segmen. `choices` adalah pilihan List yang
/// sudah diambil berurutan; bila List berikutnya belum dipilih,
/// hasilnya `NeedChoice` berisi pilihan terolah untuk panel.
pub fn expand(
    body: &str,
    ctx: &MacroContext,
    choices: &[usize],
) -> Result<Expansion, ExpandError> {
    let mut expander = Expander {
        ctx,
        choices,
        choice_index: 0,
        rng: Rng(ctx.seed),
        unknown: Vec::new(),
        preview_mode: false,
    };
    let mut segments = Vec::new();
    expander.expand_into(body, 0, &mut segments)?;
    Ok(Expansion {
        segments,
        unknown: expander.unknown,
    })
}

/// Teks pratinjau dari segmen: aksi menjadi penanda terbaca.
pub fn segments_to_preview_text(segments: &[Segment], language: Language) -> String {
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Text(text) | Segment::Print(text) => out.push_str(text),
            Segment::Control(actions) => {
                for action in actions {
                    match action {
                        ControlAction::Delay(ms) => {
                            out.push_str(&format!("[{} {ms} ms]", if language.is_english() { "pause" } else { "jeda" }));
                        }
                        ControlAction::Key { mods, vk } => {
                            let mut label = String::new();
                            for m in mods {
                                label.push_str(match m {
                                    0x11 => "Ctrl+",
                                    0x12 => "Alt+",
                                    0x10 => "Shift+",
                                    0x5B => "Win+",
                                    _ => "",
                                });
                            }
                            label.push_str(&vk_label(*vk, language));
                            out.push_str(&format!("[{label}]"));
                        }
                    }
                }
            }
            Segment::Open { target, .. } => out.push_str(&format!("[{}: {target}]", if language.is_english() { "Open" } else { "Buka" })),
        }
    }
    out
}

fn vk_label(vk: u16, language: Language) -> String {
    match vk {
        0x09 => "Tab".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x20 => if language.is_english() { "Space" } else { "Spasi" }.to_string(),
        0x08 => "Backspace".to_string(),
        0x2E => "Delete".to_string(),
        0x2D => "Insert".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x26 => if language.is_english() { "Arrow Up" } else { "Panah Atas" }.to_string(),
        0x28 => if language.is_english() { "Arrow Down" } else { "Panah Bawah" }.to_string(),
        0x25 => if language.is_english() { "Arrow Left" } else { "Panah Kiri" }.to_string(),
        0x27 => if language.is_english() { "Arrow Right" } else { "Panah Kanan" }.to_string(),
        0x2C => "PrintScreen".to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        _ => (vk as u8 as char).to_string(),
    }
}

/// Apakah templat berisi List atau Open di mana pun (termasuk di
/// dalam pilihan List), sehingga perlu panel sebelum tempel?
pub fn needs_interaction(body: &str) -> bool {
    fn scan(input: &str, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let bytes = input.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                if let Some(call) = parse_call(input, i) {
                    match classify(call.name) {
                        MacroKind::List | MacroKind::Open => return true,
                        MacroKind::Print | MacroKind::RandomFromList => {
                            if scan(call.body, depth + 1) {
                                return true;
                            }
                        }
                        _ => {}
                    }
                    i = call.end;
                    continue;
                }
            }
            i += 1;
        }
        false
    }
    scan(body, 0)
}

/// Pratinjau: olah tanpa pilihan. List tampil sebagai daftar pilihan
/// terolah, Open sebagai penanda target, Control sebagai penanda
/// tombol. Tidak menjalankan aksi apa pun.
pub fn preview(body: &str, ctx: &MacroContext) -> MacroPreview {
    let mut expander = Expander {
        ctx,
        choices: &[],
        choice_index: 0,
        rng: Rng(ctx.seed),
        unknown: Vec::new(),
        preview_mode: true,
    };
    let mut segments = Vec::new();
    // Mode pratinjau tidak pernah minta pilihan.
    let _ = expander.expand_into(body, 0, &mut segments);
    let text = segments_to_preview_text(&segments, ctx.language);
    let open_targets = segments
        .iter()
        .filter_map(|s| match s {
            Segment::Open { target, .. } => Some(target.clone()),
            _ => None,
        })
        .collect();
    MacroPreview {
        text,
        unknown: expander.unknown,
        has_list: contains_kind(body, MacroKind::List),
        open_targets,
    }
}

fn contains_kind(body: &str, kind: MacroKind) -> bool {
    fn scan(input: &str, depth: usize, kind: MacroKind) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let bytes = input.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                if let Some(call) = parse_call(input, i) {
                    if classify(call.name) == kind || scan(call.body, depth + 1, kind) {
                        return true;
                    }
                    i = call.end;
                    continue;
                }
            }
            i += 1;
        }
        false
    }
    scan(body, 0, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Minggu, 20 Desember 2026, 13:48:42 WIB.
    fn fixed_now() -> DateTime {
        DateTime {
            year: 2026,
            month: 12,
            day: 20,
            hour: 13,
            minute: 48,
            second: 42,
        }
    }

    fn ctx() -> MacroContext {
        MacroContext {
            now: fixed_now(),
            tz_offset_minutes: Some(420),
            clip_current: "isi clipboard".to_string(),
            clip_sensitive: false,
            clip_history: vec!["terbaru".to_string(), "kedua".to_string()],
            seed: 42,
            language: Language::Indonesian,
        }
    }

    fn text_of(body: &str) -> String {
        let expansion = expand(body, &ctx(), &[]).expect("olah");
        segments_to_preview_text(&expansion.segments, Language::Indonesian)
    }

    #[test]
    fn extime_all_codes_fixed_date() {
        let now = fixed_now();
        assert_eq!(now.weekday_sun0(), 0); // Minggu
        let cases = [
            ("#a", "Min"),
            ("#A", "Minggu"),
            ("#b", "Des"),
            ("#B", "Desember"),
            ("#c", "20/12/2026 13:48:42"),
            ("#d", "20"),
            ("#H", "13"),
            ("#I", "01"),
            ("#j", "354"),
            ("#m", "12"),
            ("#M", "48"),
            ("#p", "PM"),
            ("#S", "42"),
            ("#U", "51"),
            ("#W", "50"),
            ("#w", "0"),
            ("#x", "20/12/2026"),
            ("#X", "13:48:42"),
            ("#y", "26"),
            ("#Y", "2026"),
            ("#z", "WIB"),
            ("#Z", "WIB"),
            ("##", "%"),
            ("\\#", "#"),
            ("###c", "%20/12/2026 13:48:42"),
            ("#A, #d #B #Y", "Minggu, 20 Desember 2026"),
            ("#H:#M", "13:48"),
        ];
        for (format, expected) in cases {
            assert_eq!(
                format_extime(format, now, Some(420), Language::Indonesian),
                expected,
                "format {format}"
            );
        }
        assert_eq!(format_extime("#z", now, Some(480), Language::Indonesian), "WITA");
        assert_eq!(format_extime("#z", now, Some(540), Language::Indonesian), "WIT");
        assert_eq!(format_extime("#z", now, Some(60), Language::Indonesian), "UTC+01:00");
        assert_eq!(format_extime("#z", now, None, Language::Indonesian), "");
    }

    #[test]
    fn extime_english_names_fixed_date() {
        let now = fixed_now();
        assert_eq!(
            format_extime("#a #A #b #B", now, Some(420), Language::English),
            "Sun Sunday Dec December"
        );
        assert_eq!(
            format_extime("+1d;#A, #d #B #Y", now, Some(420), Language::English),
            "Monday, 21 December 2026"
        );
        assert_eq!(
            format_extime("#c #x #X", now, Some(420), Language::English),
            "20/12/2026 13:48:42 20/12/2026 13:48:42"
        );
    }

    #[test]
    fn extime_day_shift_crosses_month_and_year() {
        let now = fixed_now();
        assert_eq!(
            format_extime("+1d;#A, #d #B #Y", now, Some(420), Language::Indonesian),
            "Senin, 21 Desember 2026"
        );
        assert_eq!(
            format_extime("+-1d;#x", now, Some(420), Language::Indonesian),
            "19/12/2026"
        );
        assert_eq!(format_extime("+12d;#x", now, Some(420), Language::Indonesian), "01/01/2027");
        assert_eq!(format_extime("+-20d;#x", now, Some(420), Language::Indonesian), "30/11/2026");
        assert_eq!(format_extime("+7d;#c", now, Some(420), Language::Indonesian), "27/12/2026 13:48:42");
        // Bukan awalan geser yang sah: diperlakukan format biasa.
        assert_eq!(format_extime("+d;#x", now, Some(420), Language::Indonesian), "+d;20/12/2026");
    }

    #[test]
    fn agung_examples_expand() {
        assert_eq!(text_of("%ExTime(###c)%"), "%20/12/2026 13:48:42");
        let body = "%List(\n%ExTime(#x)%\n%ExTime(#H:#M)%\n%ExTime(#X)%\n%ExTime(#c)%\n%ExTime(###x)%\n%ExTime(###c)%\n%ExTime(#A)%\n%ExTime(#d #B #Y)%\n)%";
        // Tanpa pilihan: minta pilihan dengan tanggal asli terolah.
        match expand(body, &ctx(), &[]) {
            Err(ExpandError::NeedChoice(options)) => {
                assert_eq!(
                    options,
                    vec![
                        "20/12/2026",
                        "13:48",
                        "13:48:42",
                        "20/12/2026 13:48:42",
                        "%20/12/2026",
                        "%20/12/2026 13:48:42",
                        "Minggu",
                        "20 Desember 2026",
                    ]
                );
            }
            other => panic!("harusnya NeedChoice, dapat {other:?}"),
        }
        // Pilihan ke-8 (indeks 7).
        let expansion = expand(body, &ctx(), &[7]).expect("pilih");
        assert_eq!(
            segments_to_preview_text(&expansion.segments, Language::Indonesian),
            "20 Desember 2026"
        );
    }

    #[test]
    fn multiple_lists_chosen_in_order() {
        let body = "%List(\nsatu\ndua\n)% dan %List(\ntiga\nempat\n)%";
        assert!(matches!(
            expand(body, &ctx(), &[]),
            Err(ExpandError::NeedChoice(_))
        ));
        assert!(matches!(
            expand(body, &ctx(), &[1]),
            Err(ExpandError::NeedChoice(_))
        ));
        let expansion = expand(body, &ctx(), &[1, 0]).expect("dua pilihan");
        assert_eq!(segments_to_preview_text(&expansion.segments, Language::Indonesian), "dua dan tiga");
    }

    #[test]
    fn random_number_in_range_and_deterministic() {
        for seed in 0..50u64 {
            let mut c = ctx();
            c.seed = seed;
            let expansion = expand("%RandomNumber(5,10)%", &c, &[]).expect("acak");
            let value: i64 = segments_to_preview_text(&expansion.segments, Language::Indonesian)
                .parse()
                .expect("angka");
            assert!((5..=10).contains(&value), "seed {seed} nilai {value}");
        }
        // Rentang terbalik tetap bekerja, batas inklusif.
        assert_eq!(text_of("%RandomNumber(7,7)%"), "7");
        let a = text_of("%RandomFromList(\nalpha\nbeta\ngamma\n)%");
        assert!(["alpha", "beta", "gamma"].contains(&a.as_str()));
        // Benih sama, hasil sama.
        assert_eq!(a, text_of("%RandomFromList(\nalpha\nbeta\ngamma\n)%"));
    }

    #[test]
    fn remark_env_clip() {
        assert_eq!(text_of("a%Remark(catatan rahasia)%b"), "ab");
        std::env::set_var("BLITZEUR_TEST_ENV", "nilai-uji");
        assert_eq!(text_of("%Env(BLITZEUR_TEST_ENV)%"), "nilai-uji");
        assert_eq!(text_of("[%Env(BLITZEUR_TIDAK_ADA_12345)%]"), "[]");
        assert_eq!(text_of("Halo %Clip()%!"), "Halo isi clipboard!");
        assert_eq!(text_of("%Clip(1)%/%Clip(2)%"), "terbaru/kedua");
        assert_eq!(text_of("[%Clip(9)%]"), "[]");
        assert_eq!(text_of("%ClipAsPlainText()%"), "isi clipboard");
        assert_eq!(text_of("%clip()%"), "isi clipboard");
    }

    #[test]
    fn unknown_and_broken_macros_stay_literal() {
        let expansion = expand("x %Dictionary(kunci)% y", &ctx(), &[]).expect("olah");
        assert_eq!(
            segments_to_preview_text(&expansion.segments, Language::Indonesian),
            "x %Dictionary(kunci)% y"
        );
        assert_eq!(expansion.unknown, vec!["Dictionary".to_string()]);
        // Peka huruf: extime bukan ExTime.
        let expansion = expand("%extime(#x)%", &ctx(), &[]).expect("olah");
        assert_eq!(expansion.unknown, vec!["extime".to_string()]);
        // Kurung tak berpasangan tidak panik, teks utuh.
        assert_eq!(text_of("%List(satu"), "%List(satu");
        assert_eq!(text_of("100% (diskon) hari ini"), "100% (diskon) hari ini");
        assert_eq!(text_of("%ExTime(#x)"), "%ExTime(#x)");
        assert_eq!(text_of(""), "");
        assert_eq!(text_of("teks biasa (kurung) 50%"), "teks biasa (kurung) 50%");
    }

    #[test]
    fn control_parse_and_delay_caps() {
        let (actions, unknown) = parse_control("TAB");
        assert_eq!(actions, vec![ControlAction::Key { mods: vec![], vk: 0x09 }]);
        assert!(unknown.is_empty());

        let (actions, _) = parse_control("ctrl_o");
        assert_eq!(
            actions,
            vec![ControlAction::Key { mods: vec![0x11], vk: b'O' as u16 }]
        );

        // Bentuk lama: jeda menempel sebelum kombinasi.
        let (actions, _) = parse_control("@1000_ctrl_v");
        assert_eq!(
            actions,
            vec![
                ControlAction::Delay(1000),
                ControlAction::Key { mods: vec![0x11], vk: b'V' as u16 },
            ]
        );

        let (actions, _) = parse_control("alt+PRINTSCREEN");
        assert_eq!(
            actions,
            vec![ControlAction::Key { mods: vec![0x12], vk: 0x2C }]
        );

        // Jeda per jeda dan total dijepit.
        let (actions, _) = parse_control("@99999 @99999 @99999");
        let total: u64 = actions
            .iter()
            .map(|a| match a {
                ControlAction::Delay(ms) => *ms,
                _ => 0,
            })
            .sum();
        assert_eq!(total, MAX_TOTAL_DELAY_MS);
        assert!(actions.iter().all(|a| match a {
            ControlAction::Delay(ms) => *ms <= MAX_DELAY_MS,
            _ => true,
        }));

        let (actions, unknown) = parse_control("BANANA");
        assert!(actions.is_empty());
        assert_eq!(unknown, vec!["Control:BANANA".to_string()]);
    }

    #[test]
    fn open_target_legacy_and_plain() {
        assert_eq!(open_target("mspaint.exe|Open||3"), "mspaint.exe");
        assert_eq!(open_target("https://example.com"), "https://example.com");
        assert_eq!(open_target("  C:\\log.txt  "), "C:\\log.txt");
        let expansion = expand("%Open(mspaint.exe|Open||3)%", &ctx(), &[]).expect("olah");
        assert_eq!(
            expansion.segments,
            vec![Segment::Open { target: "mspaint.exe".to_string(), derived: false }]
        );
        // Tidak peka huruf.
        let expansion = expand("%open(https://example.com)%", &ctx(), &[]).expect("olah");
        assert_eq!(
            expansion.segments,
            vec![Segment::Open { target: "https://example.com".to_string(), derived: false }]
        );
    }

    #[test]
    fn segments_sequence_and_print_nesting() {
        let expansion = expand(
            "Halo%Control(TAB)%%Print(tgl %ExTime(#x)% )%selesai",
            &ctx(),
            &[],
        )
        .expect("olah");
        assert_eq!(
            expansion.segments,
            vec![
                Segment::Text("Halo".to_string()),
                Segment::Control(vec![ControlAction::Key { mods: vec![], vk: 0x09 }]),
                Segment::Print("tgl 20/12/2026 ".to_string()),
                Segment::Text("selesai".to_string()),
            ]
        );
    }

    #[test]
    fn preview_shows_processed_result() {
        let p = preview("Tanggal %ExTime(#d #B #Y)%", &ctx());
        assert_eq!(p.text, "Tanggal 20 Desember 2026");
        assert!(p.unknown.is_empty());
        assert!(!p.has_list);

        let p = preview("%List(\n%ExTime(#x)%\n%ExTime(#H:#M)%\n)%", &ctx());
        assert_eq!(p.text, "[Pilihan: 20/12/2026 / 13:48]");
        assert!(p.has_list);

        let p = preview("%Open(https://example.com)%", &ctx());
        assert_eq!(p.text, "[Buka: https://example.com]");
        assert_eq!(p.open_targets, vec!["https://example.com".to_string()]);

        let p = preview("Halo %Foo(bar)% %RandomNumber(x)%", &ctx());
        assert!(!p.text.contains("%Foo"));
        assert!(p.text.contains("[makro tidak dikenal: Foo]"));
        assert_eq!(p.unknown.len(), 2);

        assert!(needs_interaction("%List(\na\n)%"));
        assert!(needs_interaction("%Open(x)%"));
        assert!(!needs_interaction("%ExTime(#x)%"));
    }
    #[test]
    fn sensitive_clip_preview_and_expand_blocked() {
        let mut context = ctx();
        context.clip_current = String::new();
        context.clip_sensitive = true;
        let previewed = preview("Nilai %Clip()%", &context);
        assert_eq!(previewed.text, "Nilai [clipboard sensitif tidak dibaca]");
        match expand("Nilai %Clip()%", &context, &[]) {
            Err(ExpandError::Blocked(message)) => {
                assert!(message.contains("bertanda sensitif"));
                assert!(message.contains("Tidak ada yang ditempel"));
            }
            other => panic!("harus Blocked, dapat {other:?}"),
        }
        // Riwayat Clip(x) bukan clipboard sekarang, tetap jalan.
        assert_eq!(
            segments_to_preview_text(
                &expand("%Clip(1)%", &context, &[]).expect("riwayat").segments,
                Language::Indonesian,
            ),
            "terbaru"
        );
    }

    #[test]
    fn derived_open_targets_are_tainted_and_validated() {
        let mut context = ctx();
        context.clip_current = "https://example.com/aman".to_string();
        let expansion = expand("%Open(%Clip()%)%", &context, &[]).expect("clip https");
        assert_eq!(expansion.segments, vec![Segment::Open {
            target: "https://example.com/aman".to_string(), derived: true,
        }]);
        assert!(validate_open_target("https://example.com/aman", true, Language::Indonesian).is_ok());
        assert!(validate_open_target("mailto:halo@example.com", true, Language::Indonesian).is_ok());
        for target in [
            "mspaint.exe", "C:\\Windows\\System32\\calc.exe", "file:///C:/rahasia.txt",
            "\\\\server\\share\\x.exe", "https://example.com/a b", "javascript:alert(1)",
            "https:example.com", "https://user@example.com", "mailto:tanpa-at",
        ] {
            assert!(validate_open_target(target, true, Language::Indonesian).is_err(), "{target}");
        }
        // Literal tetap boleh program/berkas.
        assert!(validate_open_target("mspaint.exe", false, Language::Indonesian).is_ok());
        // Taint melewati List terpilih dan Env kosong.
        let expansion = expand("%Open(%List(\nhttps://example.com\n%Clip()%\n)%)%", &context, &[1]).expect("list clip");
        assert!(matches!(expansion.segments.as_slice(), [Segment::Open { derived: true, .. }]));
        std::env::set_var("BLITZEUR_UJI_TARGET", "calc.exe");
        let expansion = expand("%Open(%Env(BLITZEUR_UJI_TARGET)%)%", &context, &[]).expect("env");
        std::env::remove_var("BLITZEUR_UJI_TARGET");
        assert!(matches!(expansion.segments.as_slice(), [Segment::Open { target, derived: true }] if target == "calc.exe"));
    }
}
