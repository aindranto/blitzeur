# Blitzeur

Templat teks cepat untuk Windows. Tekan **Ctrl+U** di aplikasi mana pun, cari templat, tekan **Enter**, teks langsung masuk ke aplikasi yang sedang aktif.

Blitzeur tinggal di tray. Semua data tersimpan lokal di komputer sendiri, dalam database SQLite di folder data aplikasi. Tidak ada akun dan tidak ada koneksi jaringan.

## Cara pakai

- **Ctrl+U** membuka dan menutup panel cepat.
- Ketik untuk mencari templat. Panah atas dan bawah untuk memilih.
- **Enter** menempel templat terpilih ke aplikasi tujuan.
- **1 sampai 9** menempel templat sesuai nomor badge, saat kotak pencarian kosong. **Alt+1 sampai Alt+9** bekerja kapan pun panel terbuka.
- **Ctrl+C** menyalin templat terpilih ke clipboard saja, tanpa menempel.
- **Esc** menutup panel.
- **Ctrl+O** menempel ulang templat terakhir yang dipakai, tanpa membuka panel.
- Tombol **Kelola** di panel, atau klik ikon tray, membuka jendela utama untuk menambah, mengubah, dan menghapus folder serta templat. Templat yang disematkan selalu tampil di atas panel.
- Menutup jendela utama hanya menyembunyikan Blitzeur ke tray. Keluar sepenuhnya lewat menu tray.

Saat pertama kali jalan, Blitzeur mengisi beberapa templat contoh berlabel "Contoh:" supaya bisa langsung dicoba. Contoh itu aman dihapus.

## Cara tempel bekerja

Sebelum panel dibuka, Blitzeur mencatat jendela yang sedang aktif. Saat Enter ditekan, panel disembunyikan, fokus dikembalikan ke jendela tujuan, teks templat ditulis ke clipboard, lalu Ctrl+V dikirim. Sesudahnya clipboard lama dipulihkan, tapi hanya kalau tidak ada aplikasi lain yang menulis clipboard di tengah jalan.

## Keterbatasan v0.1

- Hanya templat teks biasa. Belum ada makro, riwayat clipboard, singkatan otomatis, atau teks berformat.
- Clipboard lama hanya dipulihkan kalau isinya teks. Kalau sebelumnya kamu menyalin gambar atau file, sesudah menempel templat clipboard akan berisi teks templat itu, dan isi lama tidak kembali.
- Aplikasi yang berjalan sebagai administrator tidak bisa ditempeli, karena Windows memblokirnya. Blitzeur menampilkan pesan jelas dan templat tetap bisa disalin lalu ditempel manual.
- Belum ada impor data dari aplikasi lain.
- Installer belum ditandatangani, jadi Windows SmartScreen mungkin menampilkan peringatan saat pertama memasang.
- Hotkey masih tetap Ctrl+U dan Ctrl+O, belum bisa diganti. Kalau kombinasi itu sudah dipakai aplikasi lain, Blitzeur tetap bisa dibuka dari tray.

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

0.1.0, versi pertama: panel cepat, jendela kelola, folder, sematkan, pencarian, dan mesin tempel yang memulihkan clipboard teks lama.
