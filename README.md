# Blitzeur

Templat teks cepat untuk Windows, plus riwayat clipboard dan makro templat. Tekan **Ctrl+U** di aplikasi mana pun, cari templat atau item riwayat, tekan **Enter**, isinya langsung masuk ke aplikasi yang sedang aktif.

Blitzeur tinggal di tray. Semua data tersimpan lokal di komputer sendiri, dalam database SQLite di folder data aplikasi. Tidak ada akun. Satu-satunya koneksi jaringan adalah cek update ke rilis publik GitHub, sekali sehari saat aplikasi dibuka, dan bisa dimatikan di Pengaturan bagian Tentang; kalau mati, tidak ada permintaan jaringan sama sekali kecuali tombol Cek update ditekan sendiri. Tidak ada data templat atau riwayat yang dikirim, dan update tidak pernah diunduh atau dipasang otomatis.

## Cara pakai

- **Ctrl+U** membuka dan menutup panel cepat. Panel selalu muncul di tengah layar tempat aplikasi tujuan berada, dan ukurannya bisa diseret dari tepi atau sudut mengikuti gerakan mouse. Ukuran terakhir diingat, posisinya tidak: tiap dibuka panel kembali ke tengah.
- Daftar panel berbentuk tree: folder bisa dibuka dan ditutup, templat menjorok di dalamnya, templat disematkan berkumpul di cabang Disematkan paling atas, dan riwayat clipboard jadi cabang sendiri paling bawah. Keadaan buka-tutup folder diingat dan sama di panel dan jendela utama. Panah atas dan bawah memilih baris, panah kanan membuka folder atau masuk ke isinya, panah kiri menutup folder atau naik ke foldernya, Enter pada folder membuka-tutup dan Enter pada templat menempel. Folder terpilih menampilkan ringkasan isinya di pratinjau samping.
- Ketik untuk mencari templat dan riwayat teks. Saat mencari, daftar jadi datar hasil pencarian, termasuk isi folder yang tertutup. Mengosongkan pencarian kembali ke tree.
- Isi lengkap item terpilih tampil sebagai pratinjau di samping daftar. Untuk templat bermakro, pratinjau menampilkan hasil olahannya, bukan rumusnya. Kalau panel diseret sempit, pratinjau pindah ke bawah daftar. Lebar kolom daftar bisa diseret dan ikut diingat.
- **Enter** menempel item terpilih ke aplikasi tujuan.
- **1 sampai 9** menempel baris sesuai nomor badge, saat kotak pencarian kosong. Badge hanya untuk baris templat dan riwayat yang terlihat, baris folder tidak bernomor. **Alt+1 sampai Alt+9** bekerja kapan pun panel terbuka.
- **Ctrl+C** menyalin hasil olahan item terpilih ke clipboard saja, tanpa menempel dan tanpa menjalankan aksi makro.
- **Esc** menutup panel, atau membatalkan langkah pilih/konfirmasi makro.
- **Ctrl+O** menempel ulang templat terakhir yang dipakai. Kalau templat itu berisi pilihan daftar atau perintah buka, panel dibuka untuk memilih atau mengonfirmasi.
- Tombol **Kelola** di panel, atau klik ikon tray, membuka jendela utama untuk menambah, mengubah, dan menghapus folder serta templat. Daftar templat di jendela utama juga berbentuk tree folder yang bisa dibuka-tutup; pencarian di sana tetap datar. Templat yang disematkan selalu tampil di cabang Disematkan paling atas panel. Ukuran jendela utama juga bisa diubah dan diingat.
- Menutup jendela utama hanya menyembunyikan Blitzeur ke tray. Keluar sepenuhnya lewat menu tray.
- Blitzeur bisa mulai otomatis saat Windows nyala, langsung tinggal di tray tanpa jendela utama. Sakelarnya di Pengaturan, bawaannya mati. Kalau memakai versi portable lalu file-nya dipindah, matikan dan nyalakan lagi sakelarnya dari tempat baru.

Saat pertama kali jalan, Blitzeur mengisi beberapa templat contoh berlabel "Contoh:" supaya bisa langsung dicoba. Contoh itu aman dihapus.

## Makro templat

Isi templat boleh mengandung makro berbentuk `%Nama(isi)%`. Makro diolah saat menempel, bisa bersarang, dan pratinjau di panel serta editor menampilkan hasil olahannya. Di editor ada tombol **Sisipkan makro** dengan daftar pilihan, jadi sintaksnya tidak perlu dihafal. Makro yang tidak dikenal ditempel apa adanya dan ditandai di pratinjau.

| Makro | Fungsi |
|---|---|
| `%ExTime(format)%` | Tanggal dan jam sekarang dengan format bebas |
| `%List(...)%` | Pilih satu baris saat menempel, pilihan tampil terolah di panel |
| `%RandomFromList(...)%` | Satu baris acak dari daftar |
| `%RandomNumber(x,y)%` | Angka acak dari x sampai y, keduanya termasuk |
| `%Clip()%`, `%Clip(x)%` | Isi clipboard sekarang, atau riwayat teks ke-x (1 yang terbaru) |
| `%ClipAsPlainText()%` | Sama dengan Clip, selalu teks polos |
| `%Print(teks)%` | Ketik teks per karakter, untuk kolom yang menolak tempel |
| `%Control(...)%` | Tekan tombol kontrol dan jeda |
| `%Open(target)%` | Buka file, alamat web, atau program, selalu minta konfirmasi |
| `%Env(NAMA)%` | Nilai environment variable, kosong bila tidak ada |
| `%Remark(...)%` | Komentar, tidak ditempel |

Nama ExTime, List, RandomFromList, RandomNumber, Env, dan Remark peka huruf besar-kecil. Control, Print, Open, dan Clip tidak.

Contoh satu templat untuk memilih format tanggal saat menempel:

```
%List(
%ExTime(#x)%
%ExTime(#H:#M)%
%ExTime(#X)%
%ExTime(#c)%
%ExTime(###x)%
%ExTime(###c)%
%ExTime(#A)%
%ExTime(#d #B #Y)%
)%
```

Dan `%ExTime(###c)%` sendirian menempelkan tanda persen diikuti tanggal-jam sekarang.

### Kode format ExTime

Nama hari dan bulan mengikuti bahasa antarmuka yang dipilih di Pengaturan, Indonesia atau English.

- `#a` nama hari pendek, `#A` nama hari lengkap (Minggu sampai Sabtu, atau Sunday sampai Saturday)
- `#b` nama bulan pendek, `#B` nama bulan lengkap (Januari sampai Desember, atau January sampai December)
- `#c` tanggal-jam lengkap, bentuknya `20/12/2026 13:48:42`
- `#d` tanggal, `#m` bulan angka, `#y` tahun dua digit, `#Y` tahun empat digit
- `#H` jam 24, `#I` jam 12, `#M` menit, `#S` detik, `#p` AM/PM
- `#x` tanggal saja (`20/12/2026`), `#X` jam saja (`13:48:42`)
- `#j` hari ke-berapa dalam setahun, `#U` dan `#W` minggu ke-berapa (awal Minggu dan awal Senin), `#w` hari angka (0 = Minggu)
- `#z` dan `#Z` zona waktu: WIB, WITA, atau WIT bila offsetnya cocok, selain itu bentuk `UTC+01:00`
- `##` tanda persen, `\#` tanda pagar
- Geser hari di depan format: `%ExTime(+1d;#A, #d #B #Y)%` tanggal besok, `%ExTime(+-1d;#x)%` tanggal kemarin, `%ExTime(+7d;#c)%` seminggu lagi

### Control dan Open

Isi `%Control(...)%` adalah token yang dipisah spasi, titik koma, atau baris baru:

- Nama tombol: `TAB`, `ENTER`, `ESC`, `SPACE`, `BACKSPACE`, `DELETE`, `INSERT`, `HOME`, `END`, `PAGEUP`, `PAGEDOWN`, panah (`UP`, `DOWN`, `LEFT`, `RIGHT`), `PRINTSCREEN`, `F1` sampai `F12`, atau satu huruf/angka.
- Kombinasi dengan pengubah memakai garis bawah atau plus: `%Control(ctrl_o)%`, `%Control(alt+TAB)%`, `%Control(ctrl_shift_v)%`. Pengubah yang dikenal: ctrl, alt, shift, win.
- Jeda ditulis `@milidetik`, misalnya `%Control(@500)%`, dan boleh menempel sebelum kombinasi seperti bentuk lama `%Control(@1000_ctrl_v)%`.
- Pagar: satu jeda paling lama 5 detik, total jeda satu templat paling lama 10 detik, dan seluruh urutan tempel dihentikan sesudah 20 detik.

`%Open(target)%` membuka target lewat shell Windows. Target literal dari templat tetap boleh program atau berkas. Target yang mengandung hasil `%Clip%` atau `%Env%` hanya boleh tautan `http`, `https`, atau `mailto`. Bentuk lama `%Open(target|verb|...|detik)%` juga diterima, yang dipakai targetnya saja. Sebelum apa pun dijalankan, panel menampilkan persis targetnya dan meminta konfirmasi. Batal berarti tidak ada yang dibuka dan tidak ada yang ditempel. Konfirmasi diminta setiap kali, tidak diingat.

Urutan templat dijalankan berurutan: teks ditempel lewat clipboard, Print diketik, Control menekan tombol, Open membuka target, lalu segmen berikutnya lanjut. Pemeriksaan aplikasi administrator berlaku sebelum urutan dimulai. Menyalin dengan Ctrl+C tidak menjalankan aksi: teks dan isi Print disalin sebagai teks, Control dan Open dilewati, dan List tetap ditanyakan dulu.

## Riwayat clipboard

Blitzeur bisa mencatat teks dan gambar yang kamu salin, termasuk screenshot misalnya dari Win+Shift+S, supaya bisa ditempel ulang dari panel. Untuk instalasi baru pencatatan mati secara bawaan dan hanya menyala bila kamu menyalakannya di Pengaturan. Pengguna lama tidak diubah diam-diam: Blitzeur menampilkan pilihan jeda, matikan, atau tetap menyala.

- Batasnya 200 teks dan 50 gambar. Lewat batas itu, yang paling lama terhapus otomatis, kecuali item yang disematkan.
- Daftar riwayat tampil 20 entri biasa dulu di panel dan jendela utama, termasuk saat mencari. Tombol **Muat lebih banyak** menambah 20 berikutnya sampai habis. Entri disematkan selalu tampil penuh di atas dan di luar hitungan 20.
- Gambar di atas 10 MB tidak dicatat. File yang disalin dari Explorer juga tidak dicatat.
- Di jendela utama ada halaman Riwayat untuk melihat, menyematkan, menghapus satu item, atau membersihkan yang tidak disematkan.
- Tombol jeda ada di kaki panel, halaman Riwayat, dan Pengaturan. Tombol bersihkan riwayat ada di halaman Riwayat dan Pengaturan; yang disematkan tetap tersimpan. Mematikan pencatatan total ada di Pengaturan. Saat jeda atau mati, tidak ada yang dicatat. Keadaan pencatatan juga tampil di menu dan tooltip tray.
- Konten yang ditandai aplikasi sumber dengan penanda sensitif Windows (ExcludeClipboardContentFromMonitorProcessing, CanIncludeInClipboardHistory bernilai 0, atau CanUploadToCloudClipboard bernilai 0) tidak dicatat. `%Clip()%` juga tidak membaca clipboard bertanda sensitif. Penanda bergantung aplikasi sumber, jadi bukan jaminan mutlak.
- Menempel gambar dari riwayat: buka panel, pilih gambarnya (pratinjaunya tampil di samping), tekan Enter. Gambar ditulis ke clipboard lalu ditempel ke aplikasi tujuan, sama seperti menempel teks.
- Riwayat hanya ada di komputer sendiri dan databasenya belum terenkripsi. Siapa pun yang bisa membuka folder data aplikasi bisa membaca isinya, jadi pakai jeda atau matikan pencatatan saat menyalin hal sensitif.

## Hotkey bisa diganti

Ctrl+U untuk panel dan Ctrl+O untuk tempel item terakhir adalah bawaan. Keduanya bisa diganti di Pengaturan jendela utama: klik kolomnya, tekan kombinasi tombol baru, lalu simpan. Kombinasi wajib memakai tombol pengubah seperti Ctrl, Alt, Shift, atau Win. Kalau kombinasi baru sudah dipakai aplikasi lain, penyimpanan gagal dengan pesan jelas dan hotkey lama tetap jalan. Ada tombol untuk kembali ke bawaan.

## Cara tempel bekerja

Sebelum panel dibuka, Blitzeur mencatat jendela yang sedang aktif. Saat Enter ditekan, panel disembunyikan, fokus dikembalikan ke jendela tujuan, isi item ditulis ke clipboard, lalu Ctrl+V dikirim. Sesudahnya clipboard lama dipulihkan dalam satu penulisan, termasuk format yang terbaca dan penanda privasinya, selama tidak ada aplikasi lain yang menulis clipboard di tengah jalan. Bila sebagian format lama tidak bisa dipulihkan, Blitzeur memberi tahu sesudah tempel. Tempelan dari Blitzeur sendiri tidak ikut tercatat sebagai riwayat baru. Untuk templat bermakro, clipboard lama dibaca sebelum urutan dimulai, jadi `%Clip()%` mengambil clipboard asli pengguna.

## Bahasa

Antarmuka tersedia dalam Bahasa Indonesia dan English. Ganti di Pengaturan jendela utama; berlaku langsung di panel, jendela utama, menu tray, pesan, dan nama hari/bulan makro `%ExTime%`. Bawaan pertama kali Bahasa Indonesia.

## Keterbatasan v0.9.1

- Belum ada singkatan otomatis, teks berformat (RTF), kamus substitusi, atau impor data dari aplikasi lain.
- Riwayat hanya mencatat teks dan gambar. File dari Explorer tidak dicatat, dan gambar di atas 10 MB dilewati.
- Database lokal belum terenkripsi, termasuk riwayat clipboard di dalamnya.
- Aplikasi yang berjalan sebagai administrator tidak bisa ditempeli, karena Windows memblokirnya. Blitzeur menampilkan pesan jelas dan item tetap bisa disalin lalu ditempel manual.
- Makro Open dan Control menjalankan aksi sungguhan di komputer. Open selalu minta konfirmasi, tetapi templat yang kamu buat sendiri tetap tanggung jawabmu.
- Installer belum ditandatangani, jadi Windows SmartScreen mungkin menampilkan peringatan saat pertama memasang.

## Build dari sumber

Butuh Node.js 22 dan Rust stable di Windows.

```powershell
npm ci
npx tauri icon src-tauri/icons/icon.png
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --bundles nsis
```

Hasilnya installer NSIS di `src-tauri/target/release/bundle/nsis/` dan exe portable di `src-tauri/target/release/blitzeur.exe`.

Teknologi: Tauri 2 dengan WebView2, inti Rust, SQLite dengan WAL dan pencarian FTS5. Antarmuka HTML/CSS/JS biasa tanpa framework.

## Versi

0.9.1: perbaikan privasi dan pengaman makro. Clipboard lama dipulihkan beserta penanda sensitifnya, `%Clip()%` tidak membaca clipboard sensitif, pengaturan privasi yang rusak atau gagal dibaca berhenti mencatat, konfirmasi Open memakai target persis yang ditampilkan dan hanya sekali, Enter prompt mengikuti fokus, aksi tempel/salin tidak dobel, dan target Open dari Clip/Env hanya boleh http, https, atau mailto. Database tetap belum terenkripsi dan installer tetap belum ditandatangani.

0.9.0: mulai otomatis saat Windows nyala. Sakelar baru di Pengaturan, bawaan mati; keadaan sakelar dibaca dari pendaftaran sebenarnya di Windows, dan peluncuran otomatis langsung tinggal di tray tanpa jendela utama, siap dari hotkey. Catatan portable yang file-nya dipindah ditulis di keterangan sakelar.

0.8.0: pesan merah state not managed saat pengaturan dimuat diperbaiki, permintaan awal dicoba lagi otomatis diam-diam dan pesan gagalnya manusiawi. Pengaturan dapat bagian Tentang berisi versi aplikasi, tombol Cek update ke rilis GitHub, dan sakelar cek otomatis sekali sehari yang bawaannya nyala dan bisa dimatikan; hasil versi baru hanya tampil di Pengaturan dengan tombol ke halaman rilis, tanpa unduh atau pasang otomatis.

0.7.1: pembeda cabang folder. Baris cabang di jendela utama dan panel jadi kartu dengan latar, garis tepi, dan jarak antar cabang, supaya folder sejajar tidak lagi terbaca bersarang; jumlah isi cabang di jendela utama jadi label "2 templat" yang ikut bahasa. Visual saja, tanpa perubahan data atau perilaku.

0.7.0: tindak lanjut audit UI. Baris daftar tidak lagi meluber, teks sekunder dan tombol utama lolos kontras di dua tema, tombol folder tidak terpotong di jendela sempit, panel minimum lebih tinggi dengan petunjuk kaki disembunyikan di lebar sempit, hover dan indikator fokus lebih jelas, ikon pencarian mengikuti tema, badge kosong disembunyikan, skala ukuran huruf dirapikan, daftar panel dikenali pembaca layar, pesan sukses tampil sesaat dekat aksi, dan konfirmasi hapus batal sendiri sesudah beberapa detik. Hitungan pemakaian templat dihapus total, tampilannya dan pencatatannya, kolom lamanya dibersihkan dari database; urutan templat sekarang diatur di Pengaturan: Nama A-Z, Terakhir dipakai, atau Terakhir diubah.

0.6.0: kontrol panel diperbaiki, panah tidak lagi menggambar ulang daftar dan hover kursor diam tidak merebut pilihan dari keyboard, klik menempel baris yang diklik. Tema Gelap, Terang, atau Ikuti sistem di Pengaturan, berlaku langsung di panel dan jendela utama.

0.5.1: perbaikan daftar templat dan riwayat jendela utama yang gagal digambar karena nama variabel bertabrakan dengan fungsi bahasa.

0.5.0: penandaan teks sensitif dihapus total, daftar riwayat tampil 20 dulu dengan tombol Muat lebih banyak (disematkan di luar hitungan), dan antarmuka dua bahasa Indonesia/English termasuk nama hari/bulan makro.

0.4.2: penandaan teks sensitif dihapus total. Daftar dan pratinjau riwayat menampilkan isi apa adanya, tautan panjang tidak lagi salah ditandai. Kendali keamanan ada di pengguna: jeda atau matikan pencatatan, dan hapus riwayat.

0.4.1: perbaikan klik mouse di panel yang hilang karena daftar digambar ulang saat hover, dan salinan dari Excel atau aplikasi kantor lain tercatat sebagai teks, bukan gambar sel. Gambar hanya dicatat bila clipboard tidak membawa teks, seperti screenshot.

0.4.0: daftar tree folder di panel dan jendela utama dengan keadaan buka-tutup yang diingat, riwayat clipboard sebagai cabang sendiri, pencarian tetap datar, dan seret ukuran panel dihitung dari acuan titik tekan awal supaya tidak melonjak.

0.3.0: makro templat lengkap kecuali kamus substitusi, pratinjau hasil olahan di panel dan editor, langkah pilih List dan konfirmasi Open di panel, tombol sisip makro di editor.

0.2.0 sebelumnya: panel selalu di tengah layar dan bisa diubah ukurannya, pratinjau samping, riwayat clipboard teks dan gambar, hotkey bisa diganti, dan clipboard lama teks maupun gambar dipulihkan sesudah menempel.

0.1.0: versi pertama dengan panel cepat, jendela kelola, folder, sematkan, dan pencarian.


---

# Blitzeur (English)

Fast text templates for Windows, plus clipboard history and template macros. Press **Ctrl+U** in any app, search for a template or history item, press **Enter**, and its content goes straight into the active app.

Blitzeur lives in the tray. All data is stored locally on your own computer, in an SQLite database in the app data folder. There is no account. The only network connection is the update check against public GitHub releases, once a day when the app opens, and it can be turned off in Settings under About; when off, there are no network requests at all except when you press Check for updates yourself. No template or history data is sent, and updates are never downloaded or installed automatically.

## How to use

- **Ctrl+U** opens and closes the quick panel. The panel always appears in the center of the screen where the target app is, and its size can be dragged from the edges or corners following the mouse. The last size is remembered, the position is not: every time it opens, the panel returns to the center.
- The panel list is a tree: folders open and close, templates indent inside them, pinned templates gather in the Pinned branch at the top, and clipboard history is its own branch at the bottom. Folder open/closed state is remembered and shared between the panel and the main window. Up and down arrows choose a row, right arrow opens a folder or moves into it, left arrow closes a folder or moves up to it, Enter on a folder toggles it and Enter on a template pastes. A selected folder shows a summary of its contents in the side preview.
- Type to search templates and text history. While searching, the list becomes flat search results, including the contents of closed folders. Clearing the search returns to the tree.
- The full content of the selected item shows as a preview beside the list. For macro templates, the preview shows the processed result, not the formula. If the panel is dragged narrow, the preview moves below the list. The list column width can be dragged and is remembered.
- **Enter** pastes the selected item into the target app.
- **1 to 9** pastes the row with that badge number while the search box is empty. Badges are only for visible template and history rows; folder rows have no number. **Alt+1 to Alt+9** works whenever the panel is open.
- **Ctrl+C** copies the processed result of the selected item to the clipboard only, without pasting and without running macro actions.
- **Esc** closes the panel, or cancels a macro choice/confirmation step.
- **Ctrl+O** pastes the last used template again. If that template contains a list choice or an open command, the panel opens to choose or confirm.
- The **Manage** button in the panel, or clicking the tray icon, opens the main window to add, edit, and delete folders and templates. The template list in the main window is also a folder tree that opens and closes; searching there stays flat. Pinned templates always show in the Pinned branch at the top of the panel. The main window size can also be changed and is remembered.
- Closing the main window only hides Blitzeur to the tray. Quit completely from the tray menu.
- Blitzeur can start automatically when Windows starts, going straight to the tray with no main window. The switch is in Settings and off by default. If you use the portable version and move its file, turn the switch off and on again from the new location.

On first run, Blitzeur fills in a few sample templates labeled "Contoh:" so you can try it right away. Those samples are safe to delete.

## Template macros

Template content may contain macros shaped `%Name(content)%`. Macros are processed when pasting, can nest, and the preview in the panel and editor shows the processed result. The editor has an **Insert macro** button with a list of choices, so the syntax does not need memorizing. Unknown macros are pasted as-is and marked in the preview.

| Macro | Function |
|---|---|
| `%ExTime(format)%` | Current date and time in a free format |
| `%List(...)%` | Choose one line when pasting; choices show processed in the panel |
| `%RandomFromList(...)%` | One random line from a list |
| `%RandomNumber(x,y)%` | Random number from x to y, both included |
| `%Clip()%`, `%Clip(x)%` | Current clipboard content, or text history entry x (1 is newest) |
| `%ClipAsPlainText()%` | Same as Clip, always plain text |
| `%Print(text)%` | Type text per character, for fields that reject pasting |
| `%Control(...)%` | Press control keys and pause |
| `%Open(target)%` | Open a file, web address, or program, always asks for confirmation |
| `%Env(NAME)%` | Environment variable value, empty when missing |
| `%Remark(...)%` | Comment, not pasted |

The names ExTime, List, RandomFromList, RandomNumber, Env, and Remark are case-sensitive. Control, Print, Open, and Clip are not.

Example of one template for choosing a date format when pasting:

```
%List(
%ExTime(#x)%
%ExTime(#H:#M)%
%ExTime(#X)%
%ExTime(#c)%
%ExTime(###x)%
%ExTime(###c)%
%ExTime(#A)%
%ExTime(#d #B #Y)%
)%
```

And `%ExTime(###c)%` alone pastes a percent sign followed by the current date and time.

### ExTime format codes

Day and month names follow the interface language chosen in Settings, Indonesian or English.

- `#a` short day name, `#A` full day name (Sunday to Saturday, or Minggu to Sabtu)
- `#b` short month name, `#B` full month name (January to December, or Januari to Desember)
- `#c` full date and time, shaped `20/12/2026 13:48:42`
- `#d` day, `#m` month number, `#y` two-digit year, `#Y` four-digit year
- `#H` 24-hour, `#I` 12-hour, `#M` minute, `#S` second, `#p` AM/PM
- `#x` date only (`20/12/2026`), `#X` time only (`13:48:42`)
- `#j` day of year, `#U` and `#W` week of year (Sunday start and Monday start), `#w` weekday number (0 = Sunday)
- `#z` and `#Z` time zone: WIB, WITA, or WIT when the offset matches, otherwise the shape `UTC+01:00`
- `##` percent sign, `\#` hash sign
- Day shift before the format: `%ExTime(+1d;#A, #d #B #Y)%` tomorrow's date, `%ExTime(+-1d;#x)%` yesterday's date, `%ExTime(+7d;#c)%` one week later

### Control and Open

The content of `%Control(...)%` is tokens separated by spaces, semicolons, or new lines:

- Key names: `TAB`, `ENTER`, `ESC`, `SPACE`, `BACKSPACE`, `DELETE`, `INSERT`, `HOME`, `END`, `PAGEUP`, `PAGEDOWN`, arrows (`UP`, `DOWN`, `LEFT`, `RIGHT`), `PRINTSCREEN`, `F1` to `F12`, or one letter/digit.
- Combinations with modifiers use underscore or plus: `%Control(ctrl_o)%`, `%Control(alt+TAB)%`, `%Control(ctrl_shift_v)%`. Known modifiers: ctrl, alt, shift, win.
- A pause is written `@milliseconds`, for example `%Control(@500)%`, and may attach before a combination like the old shape `%Control(@1000_ctrl_v)%`.
- Limits: one pause at most 5 seconds, total pauses in one template at most 10 seconds, and the whole paste sequence is stopped after 20 seconds.

`%Open(target)%` opens the target through the Windows shell. A literal template target may still be a program or file. A target containing a `%Clip%` or `%Env%` result may only be an `http`, `https`, or `mailto` link. The old shape `%Open(target|verb|...|seconds)%` is also accepted; only the target is used. Before anything runs, the panel shows the exact target and asks for confirmation. Cancelling means nothing is opened and nothing is pasted. Confirmation is asked every time, never remembered.

A template sequence runs in order: text is pasted through the clipboard, Print is typed, Control presses keys, Open opens the target, then the next segment continues. The administrator-app check applies before the sequence starts. Copying with Ctrl+C runs no actions: text and Print content are copied as text, Control and Open are skipped, and List is still asked first.

## Clipboard history

Blitzeur records text and images you copy, including screenshots such as from Win+Shift+S, so they can be pasted again from the panel. Recording is on from the first run.

- The limit is 200 texts and 50 images. Past that, the oldest are deleted automatically, except pinned items.
- The history list shows 20 regular entries first in the panel and main window, including while searching. The **Load more** button adds the next 20 until exhausted. Pinned entries always show in full at the top, outside the count of 20.
- Images over 10 MB are not recorded. Files copied from Explorer are not recorded either.
- The main window has a History page to view, pin, delete one item, or clear the unpinned ones.
- The pause button is in the panel footer, the History page, and Settings. Turning recording off completely is in Settings. While paused or off, nothing is recorded.
- Pasting an image from history: open the panel, choose the image (its preview shows beside the list), press Enter. The image is written to the clipboard and pasted into the target app, just like pasting text.
- History exists only on your own computer and its database is not encrypted yet. Anyone who can open the app data folder can read its contents, so use pause or turn recording off when copying sensitive things.

## Clipboard history privacy

For new installs, history recording is off by default and only starts if you turn it on in Settings. Existing users are not changed silently: Blitzeur shows a choice to pause, turn off, or keep recording. Content marked sensitive by the source app with the Windows markers ExcludeClipboardContentFromMonitorProcessing, CanIncludeInClipboardHistory set to 0, or CanUploadToCloudClipboard set to 0 is not recorded. `%Clip()%` also does not read a sensitive clipboard. Markers depend on the source app, so this is not an absolute guarantee. Pause and clear-history buttons are in the History page and Settings, pinned entries are kept when clearing, and the recording state shows in the tray menu and tooltip. The database is not encrypted.

## Hotkeys can be changed

Ctrl+U for the panel and Ctrl+O for pasting the last item are the defaults. Both can be changed in the main window Settings: click the field, press the new key combination, then save. The combination must use a modifier such as Ctrl, Alt, Shift, or Win. If the new combination is already used by another app, saving fails with a clear message and the old hotkey keeps working. There is a button to restore the defaults.

## Language

The interface is available in Indonesian and English. Change it in the main window Settings; it applies immediately in the panel, main window, tray menu, messages, and `%ExTime%` macro day/month names. The first-run default is Indonesian.

## How pasting works

Before the panel opens, Blitzeur records the active window. When Enter is pressed, the panel hides, focus returns to the target window, the item content is written to the clipboard, then Ctrl+V is sent. Afterwards the old clipboard is restored in one write, including readable formats and its privacy markers, as long as no other app wrote to the clipboard in between. If some previous formats cannot be restored, Blitzeur says so after pasting. Blitzeur's own pastes are not recorded as new history. For macro templates, the old clipboard is read before the sequence starts, so `%Clip()%` takes the user's original clipboard.

## Limitations of v0.9.1

- No automatic abbreviations, formatted text (RTF), substitution dictionary, or import from other apps yet.
- History only records text and images. Files from Explorer are not recorded, and images over 10 MB are skipped.
- The local database is not encrypted yet, including the clipboard history inside it.
- Apps running as administrator cannot be pasted into, because Windows blocks it. Blitzeur shows a clear message and the item can still be copied and pasted manually.
- Open and Control macros run real actions on the computer. Open always asks for confirmation, but templates you create yourself remain your responsibility.
- The installer is not signed yet, so Windows SmartScreen may show a warning on first install.

## Build from source

Needs Node.js 22 and stable Rust on Windows.

```powershell
npm ci
npx tauri icon src-tauri/icons/icon.png
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --bundles nsis
```

The result is an NSIS installer in `src-tauri/target/release/bundle/nsis/` and a portable exe in `src-tauri/target/release/blitzeur.exe`.

Technology: Tauri 2 with WebView2, a Rust core, SQLite with WAL and FTS5 search. The interface is plain HTML/CSS/JS without a framework.

## Versions

0.9.1: privacy and macro-safety fixes. The previous clipboard is restored with its sensitive markers, `%Clip()%` does not read a sensitive clipboard, broken or unreadable privacy settings stop recording, Open confirmation uses the exact displayed target once only, prompt Enter follows focus, paste/copy actions do not run twice, and Open targets from Clip/Env may only use http, https, or mailto. The database is still unencrypted and the installer is still unsigned.

0.9.0: start automatically when Windows starts. A new switch in Settings, off by default; the switch state is read from the actual registration in Windows, and an automatic launch goes straight to the tray with no main window, ready from the hotkey. The note about a moved portable file is written under the switch.

0.8.0: the red state not managed message while settings load is fixed; initial requests retry silently and failure messages are human. Settings gains an About section with the app version, a Check for updates button against GitHub releases, and a once-a-day automatic check switch that is on by default and can be turned off; a new version only shows in Settings with a button to the release page, with no automatic download or install.

0.7.1: folder branch distinction. Branch rows in the main window and panel are now cards with a background, border, and spacing between branches, so sibling folders no longer read as nested; the branch count in the main window is a "2 templates" label that follows the language. Visual only, no data or behaviour change.

0.7.0: UI audit follow-up. List rows no longer overflow, secondary text and primary buttons pass contrast in both themes, folder buttons are not clipped in a narrow window, the minimum panel is taller with footer hints hidden at narrow widths, hover and focus indicators are clearer, the search icon follows the theme, empty badges are hidden, the font-size scale is tidied, the panel list is recognised by screen readers, success messages appear briefly near the action, and delete confirmations cancel themselves after a few seconds. Template use counts are removed entirely, display and recording alike, with the old column cleaned out of the database; template order is now set in Settings: Name A-Z, Last used, or Last modified.

0.6.0: panel controls fixed, arrows no longer redraw the list and a stationary cursor hover no longer steals the selection from the keyboard, clicks paste the clicked row. Dark, Light, or Follow system theme in Settings, applied immediately in the panel and main window.

0.5.1: fixed the main-window template and history lists failing to render because a variable name collided with the language function.

0.5.0: sensitive-text marking removed completely, the history list shows 20 first with a Load more button (pinned outside the count), and a bilingual Indonesian/English interface including macro day/month names.

0.4.2: sensitive-text marking removed completely. The history list and preview show content as-is; long links are no longer wrongly marked. Security control stays with the user: pause or turn off recording, and delete history.

0.4.1: fixed panel mouse clicks lost because the list was redrawn on hover, and copies from Excel or other office apps are recorded as text, not a cell image. Images are only recorded when the clipboard carries no text, such as screenshots.

0.4.0: folder tree list in the panel and main window with remembered open/closed state, clipboard history as its own branch, searching stays flat, and panel resize dragging is computed from the initial press anchor so it does not jump.

0.3.0: complete template macros except the substitution dictionary, processed-result preview in the panel and editor, List choice and Open confirmation steps in the panel, and an insert-macro button in the editor.

0.2.0 before that: the panel always centers on screen and can be resized, side preview, text and image clipboard history, changeable hotkeys, and the old text or image clipboard is restored after pasting.

0.1.0: the first version with the quick panel, manage window, folders, pinning, and search.
