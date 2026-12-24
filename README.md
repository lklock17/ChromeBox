# ChromeBox

Panel desktop lintas platform (**Windows** & **Linux**) berbasis **Tauri v2** (Rust + Vanilla JS) untuk mengelola, membuka, membuat, memisahkan, dan memindai banyak profil **Google Chrome** sekaligus dengan cepat.

- **Developer**: **Devcurl**
- **Telegram**: [@DevcURL1337](https://t.me/DevcURL1337)

---

## Download & Instalasi

Unduh installer versi terbaru langsung dari halaman **[GitHub Releases](https://github.com/lklock17/ChromeBox/releases/latest)** (atau dari tab **Actions** untuk build Linux `.deb` & `.AppImage`):

### Windows (x64)
- **`ChromeBox_1.3.1_x64-setup.exe`** *(NSIS Installer — disarankan untuk sebagian besar pengguna)*
- **`ChromeBox_1.3.1_x64_en-US.msi`** *(MSI Installer)*

### Linux (amd64 / x86_64)
- **`ChromeBox_<versi>_amd64.AppImage`** *(Portable — jalankan langsung dengan `chmod +x` lalu `./ChromeBox_*.AppImage`)*
- **`ChromeBox_<versi>_amd64.deb`** *(Ubuntu / Debian — install dengan `sudo apt install ./ChromeBox_*.deb`)*

### Persyaratan Sistem
- **Windows**: Windows 10 / Windows 11 (64-bit / x64), Google Chrome, Microsoft Edge WebView2 Runtime.
- **Linux**: Ubuntu 22.04+ / distro berbasis Debian atau Linux desktop dengan WebKitGTK (`libwebkit2gtk-4.1`), `curl`, dan Google Chrome / Chromium terpasang (`~/.config/google-chrome` atau `~/.config/chromium`).

> **Catatan Windows SmartScreen**: Karena installer belum memiliki sertifikat penandatanganan (*unsigned*), jika muncul peringatan *"Windows protected your PC"*, klik **More info** lalu klik **Run anyway**.
>
> **Catatan Fitur Khusus OS**: Di **Linux**, manajemen profil penuh, multi-akun, Proxy Per-Profil + FlashProxy API, Copy Email, Kartu Custom, dan badge status **`Open`** berjalan native; sedangkan otomatisasi *Windows UI Automation (UIA)* pada Scan AG penuh & Auto-Login otomatis hanya aktif di **Windows** (di Linux halaman tetap dibuka agar dapat diselesaikan secara manual).

---

## Fitur Utama

- **Deteksi Otomatis Profil Chrome**: membaca seluruh profil Chrome dari `%LOCALAPPDATA%\Google\Chrome\User Data\Local State` dan `Preferences` tiap profil lengkap dengan avatar asli (`Google Profile Picture.png`) dan warna aksen.
- **Status Akun & Deteksi Plan Google**:
  - Status autentikasi per profil dan per akun: **Login**, **Paused**, dan **Logout**.
  - Deteksi otomatis **Plan Google** (`AI Pro`, `AI Ultra`, `AI Plus`, `Workspace`, `Free`) dari `ai_subscription_tier` / `hosted_domain`, plus override manual di modal Edit.
- **Buat Profil Baru (4 Mode: Kosong, Email Saja, Auto-Login Gmail + TOTP 2FA, & Create Gmail + Proxy)**:
  - **Kosong**: membuat folder profil baru (`Profile N` atau nama kustom) dan langsung membuka Chrome.
  - **Email Saja**: cukup isi alamat email (mis. `nama@gmail.com`) untuk menyimpan label profil tanpa menjalankan auto-login.
  - **Auto-Login Gmail + TOTP**: masukkan format `email|password|totp_secret` (atau `email|password`, mendukung juga pemisah `----`). ChromeBox otomatis membuka Chrome baru ke halaman login Gmail, mengisi email, password, memilih opsi **Google Authenticator**, menghasilkan kode TOTP 6 digit (RFC 6238), serta melewati prompt pemulihan/alamat hingga masuk inbox Gmail via Windows UI Automation.
  - **Create Gmail & Centang Gunakan Proxy**: tombol **Create Gmail** membuka profil baru langsung ke halaman pendaftaran Gmail resmi, lengkap dengan opsi centang **Gunakan Proxy** agar langsung berjalan terisolasi dengan IP proxy.
- **Status `Open` Real-Time & Fokus Jendela Aktif**: badge hijau **`Open`** di pojok kanan atas kartu untuk profil yang sedang terbuka; klik kartu langsung fokus ke jendela Chrome yang sudah ada tanpa membuka jendela/tab baru.
- **Salin Email 1-Klik & Kartu Profil Custom Seragam**: tombol salin alamat email pada setiap akun Google (Grid, List, modal Edit), serta kartu Profil Custom yang seragam dengan profil standar (menampilkan status Login/Paused/Logout, AG Aktif/Suspend, Plan, avatar Google, Copy Email, dan dukungan Scan AG).
- **Proxy Per-Profil Anti-Logout + Auto-Generate FlashProxy API (Hijau = Aktif / Biru = Nonaktif)**:
  - Pengaturan proxy disimpan di menu **Pengaturan → Proxy & API**: pilih **Daftar Proxy (List)** berbagai format (`host:port:user:pass`, `user:pass@host:port`, `http://`, `https://`, `socks5://`, `host:port`) atau **FlashProxy API** (`flash.io/docs/api`) untuk auto-generate proxy otomatis saat ikon dunia diaktifkan.
  - **Ikon Dunia di Setiap Kartu**: klik ikon dunia untuk mengaktifkan (**Hijau**) atau mematikan (**Biru**) proxy pada profil tersebut, dilengkapi **Tes Proxy** (cek IP keluar, lokasi, ISP, latensi).
  - **Local Proxy Relay + Proteksi Cookie `v20` + Deteksi Konflik**: autentikasi proxy (`username:password`) ditangani otomatis tanpa popup login di Chrome. Profil standar tetap dijalankan di folder default `User Data` lewat konfigurasi per-profil agar cookie App-Bound `v20` tetap aman dan tidak logout, dilengkapi mode passthrough `Direct` saat proxy dimatikan, deteksi background Chrome terkunci dengan restart 1-klik, serta deteksi otomatis ekstensi proxy/VPN yang bentrok (`Proxy Switcher`, `Browsec VPN`, dll.) dengan tombol 1-klik menuju `chrome://extensions`.
- **Hapus Profil Chrome**: tombol hapus pada setiap kartu profil (kecuali `Default`) beserta modal konfirmasi; menghapus folder profil secara permanen sekaligus membersihkan entri di `Local State`.
- **Multi-Akun & Mode Pisah per Akun**:
  - Menampilkan semua akun Google di dalam 1 profil (2–5+ akun) lengkap dengan slot `/u/0`, `/u/1`, `/u/2`.
  - Toggle **Pisah Akun** memecah profil multi-akun menjadi kartu terpisah per akun + tombol bantu **Pisah ke Profil Chrome Baru**.
- **Scan Status Antigravity Otomatis Tanpa Ekstensi (1–5 Paralel + Auto Appeal + Auto Close)**:
  - Menggunakan **Windows UI Automation native** langsung dari backend Rust `chromebox.exe` (tidak perlu memasang ekstensi).
  - Otomatis membaca halaman `https://antigravity.google.com/appeal?authuser=N`, menandai **AG Aktif (Hijau)** atau **AG Suspend (Merah)**, otomatis mencentang persetujuan ToS & klik **Submit Appeal** saat suspend, lalu menutup tab/jendela scan secara otomatis.
- **Tampilan Modern & Sidebar Mode Ikon**: custom titlebar gelap terintegrasi plus tombol ciutkan/lebarkan sidebar di pojok kiri atas untuk mengubah sidebar menjadi rail ikon ringkas dengan ikon berwarna sesuai kategori.
- **Auto & Manual Update via GitHub Releases**: pengecekan pembaruan otomatis saat aplikasi dibuka (dapat diatur di Pengaturan) maupun manual melalui tombol **Cek Update** di kiri bawah, lengkap dengan unduh dan instalasi installer terbaru dalam 1 klik.
- **Manajemen Lengkap**: Grup / Tag (buka seluruh profil dalam 1 grup dengan 1 klik), Favorit (*Pin*), pencarian cepat (`Ctrl+K`), tampilan **Grid / List**, dan dukungan **Profil Custom (`--user-data-dir`)** untuk Chrome portable.

---

## Cara Penggunaan

### 1. Instalasi & Menjalankan ChromeBox
1. Jalankan `ChromeBox_1.3.1_x64-setup.exe` dan ikuti proses instalasi sampai selesai.
2. Buka **ChromeBox** dari Start Menu atau shortcut Desktop.
3. Pada tampilan utama, ChromeBox otomatis menampilkan seluruh profil Google Chrome yang terdeteksi beserta email, plan, dan status login-nya.

### 2. Membuka Profil, Pencarian & Filter
- **Buka Profil**: klik langsung kartu atau baris profil untuk membuka Chrome dengan profil tersebut.
- **Pencarian Cepat**: tekan `Ctrl+K` (atau `/`), lalu ketik nama profil, nomor folder, email, plan (`pro`/`ultra`), atau status AG (`aktif`/`suspend`).
- **Filter Sidebar & Mode Ikon**: gunakan menu di panel kiri (*Semua Profil*, *Favorit*, *Sering Dipakai*, *AG Aktif*, *AG Suspend*, *AG Belum Dicek*, *Login Aktif*, *Paused*, *Logout*, *Punya Plan*, *Multi-Akun*). Klik tombol panel di pojok kiri atas titlebar untuk menciutkan sidebar menjadi mode ikon saja (arahkan kursor untuk melihat tooltip nama & jumlah).
- **Pisah Akun**: klik tombol **Pisah Akun** di toolbar atas jika 1 profil berisi beberapa akun Google dan Anda ingin melihatnya sebagai kartu terpisah.
- **Aksi Cepat pada Kartu**:
  - Ikon **Dunia**: toggle proxy per profil (**Hijau = Proxy Aktif**, **Biru = Proxy Nonaktif**; jika memilih mode FlashProxy API di Pengaturan, klik ikon dunia otomatis men-generate proxy baru).
  - Ikon **Bintang**: sematkan ke *Favorit*.
  - Ikon **Incognito**: buka profil di mode penyamaran.
  - Ikon **Folder**: buka folder profil di Windows Explorer.
  - Ikon **Pensil**: edit alias, grup, catatan, plan manual, pengaturan proxy profil, URL startup, dan argumen CLI Chrome.
  - Klik tombol **Refresh (`F5`)** jika Anda baru saja login/mengubah sesuatu di Chrome agar status diperbarui.

### 3. Mengatur Proxy Per-Profil & FlashProxy API
1. Buka **Pengaturan** (ikon roda gigi di kiri bawah) → pilih tab **Proxy & API**.
2. Pilih sumber proxy sesuai kebutuhan:
   - **Daftar Proxy (List)**: paste daftar proxy multi-baris format bebas (`host:port:user:pass`, `user:pass@host:port`, `http://...`, `socks5://...`, `host:port`), lalu klik **Tes Baris #1** bila ingin memeriksa IP keluar.
   - **FlashProxy API (Auto-Generate)**: masukkan API Key (`fpk_live_...` dengan izin `usage` & `proxies`), klik **Hubungkan**, pilih **Plan**, **Negara**, **Protokol**, dan **Session** (`rotating` / `sticky`).
3. Klik **Simpan Pengaturan**.
4. Pada kartu profil mana pun, klik **ikon dunia** hingga berwarna **Hijau** (atau **Biru** untuk mematikan) lalu buka profil. Jika profil tersebut masih terbuka di background Chrome tanpa proxy atau memiliki ekstensi VPN/proxy yang bentrok, ChromeBox akan menawarkan tombol 1-klik untuk mengatasinya tanpa logout.

### 4. Membuat Profil Chrome Baru (+ Create Gmail & Auto-Login TOTP)
1. Klik tombol **+ Profil Baru** di kiri bawah sidebar.
2. Centang **Gunakan Proxy** bila ingin profil baru langsung memakai proxy (dari Daftar Proxy atau auto-generate FlashProxy API).
3. Pilih aksi sesuai kebutuhan:
   - **Create Gmail**: klik tombol **Create Gmail** untuk langsung membuat profil baru dan membuka halaman pendaftaran akun Gmail resmi.
   - **Profil Kosong**: biarkan kolom email kosong → klik **Buat dan Buka Chrome**.
   - **Simpan Email Saja (Tanpa Auto-Login)**: isi email saja, contoh:
     ```text
     nama.akun@gmail.com
     ```
     Profil akan diberi label email tersebut dan dibuka di Chrome tanpa login otomatis.
   - **Auto-Login Gmail (dengan atau tanpa TOTP 2FA)**: isi salah satu format berikut:
     ```text
     email@gmail.com|password|TOTP_SECRET
     email@gmail.com|password
     email@gmail.com----password----recovery@gmail.com----TOTP_SECRET
     ```
     Lalu klik **Buat Profil & Auto-Login**.
4. **Pantau Progres**: banner status di bagian atas panel akan menampilkan langkah auto-login secara live (*Mengisi email...*, *Mengisi password...*, *Memilih metode Google Authenticator...*, *Memasukkan kode TOTP...*, hingga *Berhasil login ke Gmail*).
   - Jika Google memunculkan **CAPTCHA (reCAPTCHA)**, ChromeBox otomatis mencentang checkbox + menyelesaikan audio challenge lewat **Deepgram Nova-2** (butuh koneksi internet; API key bisa diisi di **Pengaturan → reCAPTCHA**, kosong = pakai key cadangan / `D:\survey\settings.json`). Bila auto-solve gagal atau tantangan berupa **verifikasi HP/QR**, status berubah menjadi **Butuh Aksi** (*waiting_manual*) — selesaikan manual di jendela Chrome yang terbuka; auto-login lanjut otomatis begitu tantangan selesai.
   - Anda dapat menekan **Stop** pada banner kapan saja untuk menghentikan proses auto-login.

### 5. Menghapus Profil Chrome
1. **Tutup terlebih dahulu** jendela Chrome yang sedang memakai profil tersebut agar file profil tidak terkunci oleh Windows.
2. Klik ikon **Tempat Sampah** di pojok kanan kartu profil (atau buka modal **Edit** lalu klik **Hapus Profil**).
3. Pada dialog konfirmasi, periksa folder dan akun lalu klik **Hapus Permanen**.
   - Folder profil akan dihapus dari disk dan entrinya dibersihkan dari `Local State` Chrome.
   - *Catatan: profil `Default` dilindungi dan tidak dapat dihapus.*

### 6. Scan Status Antigravity (`Scan AG`)
1. Klik tombol **Scan AG** di toolbar atas.
2. Pilih cakupan akun (*Belum dicek*, *Yang tampil di layar*, atau *Semua akun login*), jumlah thread paralel (`1`–`5`, default `3`), dan centang opsi auto-submit appeal bila diperlukan.
3. Klik **Mulai Scan**. ChromeBox akan memproses antrean secara paralel dan memperbarui badge **AG Aktif (Hijau)** / **AG Suspend (Merah)** otomatis.
4. Anda bisa menghentikan scan atau menandai hasil job aktif secara manual lewat tombol **Aktif / Suspend / Lewati** pada bar progres.

### 7. Mengelola Grup, Profil Custom & Pengaturan
- **Grup / Tag**: klik ikon **+** di bagian *Grup / Tag* pada sidebar untuk membuat grup baru, lalu atur grup tiap profil melalui modal **Edit**. Klik nama grup di sidebar lalu tekan **Buka Semua di Grup** untuk meluncurkan seluruh profil dalam grup sekaligus.
- **Profil Custom**: buka menu **Profil Custom** di sidebar untuk menambahkan folder `--user-data-dir` terpisah (mis. Chrome portable).
- **Pengaturan**: klik ikon **Roda Gigi** di kiri bawah untuk mengatur *Minimize saat buka profil*, *Cek pembaruan otomatis*, *Proxy & FlashProxy API*, default thread scan, path `chrome.exe` kustom, atau folder `User Data` kustom.

### 8. Cek & Install Update (Auto / Manual)
- **Auto Update**: secara default ChromeBox mengecek versi terbaru di GitHub Releases setiap kali dibuka. Jika ada versi lebih baru, banner **Update Tersedia** akan muncul di bagian atas.
- **Manual Update**: klik tombol **Cek Update** di kiri bawah sidebar (atau **Cek Update Sekarang** di menu Pengaturan).
- Pada jendela update, klik **Download & Install Otomatis** untuk mengunduh dan menjalankan installer versi terbaru secara otomatis (atau klik **Buka Halaman Release** untuk mengunduh manual).

---

## Pengembangan & Build dari Source

Prasyarat: **Node.js (v18+)** dan **Rust (`cargo`)** sudah terpasang.

```powershell
# Install dependensi frontend
npm install

# Jalankan mode pengembangan (live reload)
npm run tauri dev

# Jalankan unit test Rust
cd src-tauri
cargo test
cd ..

# Build aplikasi release tanpa installer (.exe langsung di src-tauri\target\release\chromebox.exe)
npx tauri build --no-bundle

# Build beserta installer Windows (NSIS .exe & MSI .msi di src-tauri\target\release\bundle\)
npm run tauri build
```

---

## Developer

- **Nama**: **Devcurl**
- **Telegram**: [@DevcURL1337](https://t.me/DevcURL1337)

*(Build otomatis untuk Linux `.deb`/`.AppImage` & Windows `.exe`/`.msi` tersedia lewat [GitHub Actions](.github/workflows/build.yml).)*
