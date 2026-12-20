# Blitzeur

Templat teks cepat untuk Windows, plus riwayat clipboard. Tekan **Ctrl+U** di aplikasi mana pun, cari templat atau item riwayat, tekan **Enter**, isinya langsung masuk ke aplikasi yang sedang aktif.

Blitzeur tinggal di tray. Semua data tersimpan lokal di komputer sendiri, dalam database SQLite di folder data aplikasi. Tidak ada akun dan tidak ada koneksi jaringan.

## Cara pakai

- **Ctrl+U** membuka dan menutup panel cepat. Panel selalu muncul di tengah layar tempat aplikasi tujuan berada, dan ukurannya bisa diseret dari tepi atau sudut. Ukuran terakhir diingat, posisinya tidak: tiap dibuka panel kembali ke tengah.
- Ketik untuk mencari templat dan riwayat teks. Panah atas dan bawah untuk memilih.
- Isi lengkap item terpilih tampil sebagai pratinjau di samping daftar. Kalau panel diseret sempit, pratinjau pindah ke bawah daftar. Lebar kolom daftar bisa diseret dan ikut diingat.
- **Enter** menempel item terpilih ke aplikasi tujuan.
- **1 sampai 9** menempel templat sesuai nomor badge, saat kotak pencarian kosong. **Alt+1 sampai Alt+9** bekerja kapan pun panel terbuka.
- **Ctrl+C** menyalin item terpilih ke clipboard saja, tanpa menempel.
- **Esc** menutup panel.
- **Ctrl+O** menempel ulang templat terakhir yang dipakai, tanpa membuka panel.
- Tombol **Kelola** di panel, atau klik ikon tray, membuka jendela utama untuk menambah, mengubah, dan menghapus folder serta templat. Templat yang disematkan selalu tampil di atas panel. Ukuran jendela utama juga bisa diubah dan diingat.
- Menutup jendela utama hanya menyembunyikan Blitzeur ke tray. Keluar sepenuhnya lewat menu tray.

Saat pertama kali jalan, Blitzeur mengisi beberapa templat contoh berlabel "Contoh:" supaya bisa langsung dicoba. Contoh itu aman dihapus.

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

Sebelum panel dibuka, Blitzeur mencatat jendela yang sedang aktif. Saat Enter ditekan, panel disembunyikan, fokus dikembalikan ke jendela tujuan, isi item ditulis ke clipboard, lalu Ctrl+V dikirim. Sesudahnya clipboard lama dipulihkan, baik isinya teks maupun gambar, selama tidak ada aplikasi lain yang menulis clipboard di tengah jalan. Tempelan dari Blitzeur sendiri tidak ikut tercatat sebagai riwayat baru.

## Keterbatasan v0.2

- Belum ada makro, singkatan otomatis, teks berformat (RTF), atau impor data dari aplikasi lain.
- Riwayat hanya mencatat teks dan gambar. File dari Explorer tidak dicatat, dan gambar di atas 10 MB dilewati.
- Database lokal belum terenkripsi, termasuk riwayat clipboard di dalamnya.
- Aplikasi yang berjalan sebagai administrator tidak bisa ditempeli, karena Windows memblokirnya. Blitzeur menampilkan pesan jelas dan item tetap bisa disalin lalu ditempel manual.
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

0.2.0: panel selalu di tengah layar dan bisa diubah ukurannya, pratinjau samping, riwayat clipboard teks dan gambar, hotkey bisa diganti, dan clipboard lama teks maupun gambar dipulihkan sesudah menempel.

0.1.0 sebelumnya: versi pertama dengan panel cepat, jendela kelola, folder, sematkan, dan pencarian.
