# Blitzeur

Templat teks cepat untuk Windows, plus riwayat clipboard dan makro templat. Tekan **Ctrl+U** di aplikasi mana pun, cari templat atau item riwayat, tekan **Enter**, isinya langsung masuk ke aplikasi yang sedang aktif.

Blitzeur tinggal di tray. Semua data tersimpan lokal di komputer sendiri, dalam database SQLite di folder data aplikasi. Tidak ada akun dan tidak ada koneksi jaringan.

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

Nama hari dan bulan selalu Bahasa Indonesia.

- `#a` nama hari pendek, `#A` nama hari lengkap (Minggu sampai Sabtu)
- `#b` nama bulan pendek, `#B` nama bulan lengkap (Januari sampai Desember)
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

`%Open(target)%` membuka target lewat shell Windows. Bentuk lama `%Open(target|verb|...|detik)%` juga diterima, yang dipakai targetnya saja. Sebelum apa pun dijalankan, panel menampilkan persis targetnya dan meminta konfirmasi. Batal berarti tidak ada yang dibuka dan tidak ada yang ditempel. Konfirmasi diminta setiap kali, tidak diingat.

Urutan templat dijalankan berurutan: teks ditempel lewat clipboard, Print diketik, Control menekan tombol, Open membuka target, lalu segmen berikutnya lanjut. Pemeriksaan aplikasi administrator berlaku sebelum urutan dimulai. Menyalin dengan Ctrl+C tidak menjalankan aksi: teks dan isi Print disalin sebagai teks, Control dan Open dilewati, dan List tetap ditanyakan dulu.

## Riwayat clipboard

Blitzeur mencatat teks dan gambar yang kamu salin, termasuk screenshot misalnya dari Win+Shift+S, supaya bisa ditempel ulang dari panel. Pencatatan menyala sejak pertama kali jalan.

- Batasnya 200 teks dan 50 gambar. Lewat batas itu, yang paling lama terhapus otomatis, kecuali item yang disematkan.
- Gambar di atas 10 MB tidak dicatat. File yang disalin dari Explorer juga tidak dicatat.
- Teks yang terlihat seperti sandi atau token disamarkan di daftar dan tidak ditampilkan otomatis.
- Di jendela utama ada halaman Riwayat untuk melihat, menyematkan, menghapus satu item, atau membersihkan yang tidak disematkan.
- Tombol jeda ada di kaki panel, halaman Riwayat, dan Pengaturan. Mematikan pencatatan total ada di Pengaturan. Saat jeda atau mati, tidak ada yang dicatat.
- Menempel gambar dari riwayat: buka panel, pilih gambarnya (pratinjaunya tampil di samping), tekan Enter. Gambar ditulis ke clipboard lalu ditempel ke aplikasi tujuan, sama seperti menempel teks.
- Riwayat hanya ada di komputer sendiri dan databasenya belum terenkripsi. Siapa pun yang bisa membuka folder data aplikasi bisa membaca isinya, jadi pakai jeda atau matikan pencatatan saat menyalin hal sensitif.

## Hotkey bisa diganti

Ctrl+U untuk panel dan Ctrl+O untuk tempel item terakhir adalah bawaan. Keduanya bisa diganti di Pengaturan jendela utama: klik kolomnya, tekan kombinasi tombol baru, lalu simpan. Kombinasi wajib memakai tombol pengubah seperti Ctrl, Alt, Shift, atau Win. Kalau kombinasi baru sudah dipakai aplikasi lain, penyimpanan gagal dengan pesan jelas dan hotkey lama tetap jalan. Ada tombol untuk kembali ke bawaan.

## Cara tempel bekerja

Sebelum panel dibuka, Blitzeur mencatat jendela yang sedang aktif. Saat Enter ditekan, panel disembunyikan, fokus dikembalikan ke jendela tujuan, isi item ditulis ke clipboard, lalu Ctrl+V dikirim. Sesudahnya clipboard lama dipulihkan, baik isinya teks maupun gambar, selama tidak ada aplikasi lain yang menulis clipboard di tengah jalan. Tempelan dari Blitzeur sendiri tidak ikut tercatat sebagai riwayat baru. Untuk templat bermakro, clipboard lama dibaca sebelum urutan dimulai, jadi `%Clip()%` mengambil clipboard asli pengguna.

## Keterbatasan v0.4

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

0.4.1: perbaikan klik mouse di panel yang hilang karena daftar digambar ulang saat hover, dan salinan dari Excel atau aplikasi kantor lain tercatat sebagai teks, bukan gambar sel. Gambar hanya dicatat bila clipboard tidak membawa teks, seperti screenshot.

0.4.0: daftar tree folder di panel dan jendela utama dengan keadaan buka-tutup yang diingat, riwayat clipboard sebagai cabang sendiri, pencarian tetap datar, dan seret ukuran panel dihitung dari acuan titik tekan awal supaya tidak melonjak.

0.3.0: makro templat lengkap kecuali kamus substitusi, pratinjau hasil olahan di panel dan editor, langkah pilih List dan konfirmasi Open di panel, tombol sisip makro di editor.

0.2.0 sebelumnya: panel selalu di tengah layar dan bisa diubah ukurannya, pratinjau samping, riwayat clipboard teks dan gambar, hotkey bisa diganti, dan clipboard lama teks maupun gambar dipulihkan sesudah menempel.

0.1.0: versi pertama dengan panel cepat, jendela kelola, folder, sematkan, dan pencarian.
