# DevDeck Implementation Plan

**Basis analisis:** `AGENTS.md`, `spec/PDR.md`, `spec/ARCHITECTURE.md`, `spec/DESIGN.md`, `spec/SECURITY.md`  
**Status:** Rencana awal; keputusan terbuka di bawah perlu diselesaikan sebelum fase yang terdampak dimulai.

## 1. Tujuan dan batas

Rencana ini mengurutkan implementasi DevDeck sebagai aplikasi desktop lokal untuk mengonfigurasi, menjalankan, memantau, dan menghentikan layanan development. Prioritas utama ialah keandalan lifecycle proses, keamanan konfigurasi dan secret, observabilitas, serta MVP Windows dengan arsitektur yang tetap mendukung Linux dan macOS.

MVP mencakup pengelolaan proyek dan layanan, eksekusi proses native, dependensi layanan, Run All/Stop All, log persisten, health check TCP/HTTP, deteksi konflik port, SSH tunnel, diagnostik, dan konfigurasi yang bertahan setelah aplikasi ditutup. Shell interaktif, cloud, kolaborasi, AI diagnostics, plugin marketplace, Docker, dan fitur P2 lain tidak masuk MVP.

Rencana tidak menetapkan detail yang belum diputuskan spesifikasi. Keputusan yang memengaruhi keamanan, format konfigurasi, integrasi, atau dukungan platform harus dikonfirmasi sebelum implementasi terkait.

## 2. Temuan analisis dokumen

### Kebutuhan dan prioritas

- P0 mencakup project/service manager, proses native, streaming stdout/stderr, lifecycle individual dan grup, dependensi, deteksi kegagalan, log persisten, health check TCP/HTTP, konflik port, serta SSH tunnel.
- P1 mencakup import/export konfigurasi dan saran diagnostik. Antarmuka konfigurasi YAML juga disebut sebagai kebutuhan, tetapi prioritasnya tidak selaras dengan tabel FR.
- P2 mencakup Docker, AI diagnostics, dan sistem plugin. Fitur ini ditahan dari MVP.
- Log viewer harus read-only terhadap stdin; DevDeck bukan terminal emulator.
- Proses yang hidup belum tentu siap. UI dan core harus menyatakan process state dan readiness secara terpisah.
- MVP perlu andal lebih dahulu di Windows. Dukungan Linux dan macOS tetap wajib sebelum rilis stabil lintas platform.

### Arsitektur dan teknologi

- `AGENTS.md` menetapkan modular monolith dengan Tauri 2, Rust, Tokio, React, TypeScript, Vite, SQLite, SQLx, Serde, dan YAML. Frontend menggunakan Tailwind CSS 4 sesuai keputusan pengguna.
- Batas tanggung jawab: presentation berkomunikasi melalui typed IPC; application core mengatur use case dan lifecycle; domain menyimpan aturan dan kontrak adapter; infrastructure menangani proses, filesystem, jaringan, credential, database, dan logging.
- Dependensi mengarah ke dalam. Frontend tidak menjalankan perintah OS dan tidak memiliki akses filesystem atau process yang unrestricted.
- `spec/ARCHITECTURE.md` kosong. Detail deployment modul, IPC, state machine, persistence model, adapter contracts, dan strategi platform belum ditentukan.
- Repository sebelum bootstrap hanya berisi dokumen; belum ada implementasi, manifest dependency, ataupun test suite untuk digunakan kembali.

### Keamanan wajib

- Anggap konfigurasi, path, argumen proses, environment, log, serta output tool sebagai input tidak tepercaya. Validasi di backend sebelum penyimpanan dan sebelum eksekusi.
- Jalankan executable dan argumen secara terpisah. Shell nonaktif secara default; shell hanya melalui mode eksplisit yang memperlihatkan shell dan command kepada pengguna.
- Jangan mengeksekusi konfigurasi proyek saat import. Tampilkan konfigurasi untuk ditinjau; pembukaan proyek bukan persetujuan eksekusi.
- Batasi operasi filesystem ke root yang diizinkan; periksa canonical path, symlink/junction, dan kondisi filesystem saat operasi berlangsung.
- Simpan credential hanya melalui secure storage OS. Jangan fallback diam-diam ke plaintext jika provider tidak tersedia.
- Redact secret sebelum data mencapai persistent log. Jangan menyimpan snapshot environment secara default.
- Batasi Tauri capabilities, IPC, concurrency, channel log, dan buffer. Jangan membuka control server atau mengirim telemetry secara default.
- Diagnosis bersifat read-only. Saran tidak boleh dijalankan otomatis dan dugaan harus dibedakan dari fakta.
- Proses yang dihentikan harus benar-benar dikelola DevDeck; jangan hentikan proses berdasarkan nama global. Force termination hanya fallback setelah graceful shutdown gagal dan dicatat.

### UX dan desain

- Terapkan visual minimalis monokrom, layout desktop dengan sidebar, dashboard, status layanan yang tidak hanya bergantung pada warna, dan komponen konsisten.
- Log memakai tampilan monospaced, stdout/stderr berbeda, timestamp, pencarian/filter, auto-scroll, copy, wrapping, serta rendering yang tetap efisien untuk output besar.
- Sediakan fokus keyboard, label aksesibel, reduced motion, loading/empty/error/success states, dan layout yang tetap berfungsi pada jendela kecil.
- Konfirmasi tindakan destruktif dan tampilkan hasil operasi asinkron dengan jelas.

## 3. Konflik, inkonsistensi, risiko, dan pertanyaan

| ID | Temuan | Dampak | Tindak lanjut |
|---|---|---|---|
| D-01 | `AGENTS.md` menunjuk `docs/PRD.md`, `docs/ARCHITECTURE.md`, dan `docs/DESIGN.md`; dokumen yang tersedia ada di `spec/`, dan PRD bernama `PDR.md`. | Acuan kanonis dan tautan dokumentasi tidak konsisten. | Konfirmasi lokasi/nama kanonis sebelum perubahan dokumentasi atau implementasi; jangan memindahkan atau mengubah spesifikasi dalam fase rencana ini. |
| D-02 | `spec/ARCHITECTURE.md` kosong, sementara `AGENTS.md` menentukan stack dan batas modular monolith. | Rincian teknis penting belum punya keputusan arsitektur tertulis. | Lengkapi keputusan arsitektur sebelum membentuk modul, kontrak IPC, schema database, dan mekanisme platform. |
| D-03 | YAML import/export diberi P1 pada FR-013, tetapi konfigurasi YAML juga masuk kebutuhan konfigurasi umum. | Batas konfigurasi MVP dan perilaku import/export tidak tegas. | Tentukan apakah MVP hanya mengedit konfigurasi melalui UI atau sudah harus membaca/menulis YAML. Tetap validasi dan tinjau konfigurasi sebelum eksekusi. |
| D-04 | SSH tunnel tercantum P0; roadmap menempatkannya di fase infrastruktur setelah orchestration. Dukungan HTTP tunnel seperti Ngrok juga disebut tanpa prioritas FR yang jelas. | Urutan dan batas adapter tunnel tidak pasti. | Tetapkan apakah SSH masuk MVP pertama, dan apakah integrasi HTTP tunnel termasuk MVP atau rilis lanjutan. |
| D-05 | PDR menyebut custom command, environment management, health check custom command, dan restart policies; security menetapkan shell off secara default dan mencegah eksekusi implisit. | Istilah “custom command”, cara interpolasi environment, dan kebijakan restart bisa menghasilkan perilaku berisiko jika tidak dibatasi. | Definisikan model executable/args, persetujuan eksplisit shell, aturan environment allowlist/interpolasi, serta kondisi dan batas restart. |
| D-06 | Target OS secure credential provider tidak seragam, khususnya ketersediaan Secret Service di Linux. | Credential feature dapat gagal atau mendorong fallback tidak aman. | Putuskan provider dan perilaku saat provider tidak tersedia; kegagalan harus tertutup aman tanpa plaintext fallback. |
| D-07 | Process readiness, health-check interval/retry, timeout, shutdown order, failure propagation, dan restart semantics belum memiliki nilai atau aturan rinci. | Status UI dan orchestration dapat berbeda antar implementasi. | Tetapkan state transition dan kebijakan default sebelum fase lifecycle/orchestration. |
| D-08 | Retensi log, format persistent log, batas entry, rotasi, dan pemulihan ketika storage penuh belum ditentukan. | Risiko disk/memori tumbuh tanpa batas atau log penting hilang. | Putuskan default retensi dan batas buffer/storage; laporkan kegagalan persistence secara jelas. |
| D-09 | SECURITY menyebut Midtrans dan Digiflazz dalam contoh external services, tetapi keduanya tidak tercantum pada cakupan produk PDR. | Contoh dapat disalahartikan sebagai kebutuhan integrasi produk. | Perlakukan sebagai contoh kebijakan keamanan saja, bukan komitmen fitur, kecuali pemilik produk menetapkan lain. |
| D-10 | Distribusi, auto-update, dan signing belum menjadi kebutuhan MVP; SECURITY menetapkan persyaratan jika auto-update kelak ditambahkan. | Rilis lintas platform belum memiliki kriteria operasional distribusi. | Putuskan strategi packaging/signing sebelum rilis stabil; jangan mengimplementasikan auto-update tanpa persetujuan dan verifikasi signature. |

### Risiko teknis utama

- **Orphan process dan PID reuse:** identitas proses tidak cukup berdasarkan PID; implementasi cleanup harus memakai mekanisme OS yang terisolasi dan diuji.
- **Race lifecycle:** start/stop/restart bersamaan dapat menciptakan duplikasi atau state yang salah; core harus menyerialisasi transisi per layanan/proyek dan menguji konkurensi.
- **Backpressure log:** proses dapat macet jika stdout/stderr tidak dibaca atau channel tak berbatas menghabiskan memori; pembacaan harus berkelanjutan dengan bounded buffering.
- **Path escape:** symlink, junction, canonicalization race, serta path di luar project root memerlukan pemeriksaan server-side saat operasi.
- **Kebocoran secret:** redaction hanya berdasarkan nama environment variable tidak memadai; lakukan sebelum persistence dan uji nilai sensitif maupun format credential.
- **Output tak tepercaya:** ANSI/escape sequence, HTML, data malformed, dan log terlalu panjang dapat merusak UI atau menghabiskan resource.
- **Beban MVP:** scope P0 mencakup proses, orchestration, logs, security, health, diagnostics, serta SSH. Gunakan tahap berurutan dan jangan mulai fitur P1/P2 sebelum kriteria MVP tercapai.
- **Dependency supply chain:** stack sudah ditentukan, tetapi library pendukung belum. Evaluasi maintenance, lisensi, platform, izin, kerentanan, transitive dependencies, dan overhead sebelum penambahan.

## 4. Batas modul dan dependensi kerja

Nama berikut adalah tanggung jawab logis, bukan keputusan struktur direktori.

1. **Domain:** project/service model, konfigurasi bertipe, aturan validasi, lifecycle state, dependency graph, error contracts, dan adapter interfaces.
2. **Application core:** project/service use cases, orchestration policy, authorization checks, lifecycle coordination, diagnostics, dan execution history.
3. **Infrastructure:** process adapter dan cleanup per OS, filesystem/path policy, YAML codec, SQLite/SQLx repository dan migrations, log pipeline/storage, health checks, port checks, secure credential provider, serta SSH integration.
4. **IPC boundary:** typed Tauri commands/events dengan validasi, scope operasi terbatas, typed errors, dan payload tanpa secret.
5. **Frontend service layer:** typed wrapper IPC dan event subscription cleanup; tidak memanggil API native mentah dari komponen.
6. **UI:** dashboard, project/service forms, lifecycle controls, log viewer, diagnostics/history, settings, dan reusable design components.

Urutan dependensi: **keputusan arsitektur → domain/config contracts → persistence dan IPC contracts → process/log infrastructure → lifecycle orchestration → UI terhubung → health/diagnostics/tunnel → stabilisasi lintas platform**. Domain tidak boleh bergantung pada Tauri, React, atau implementasi OS. Frontend tidak boleh menjadi sumber kebenaran status layanan.

Stack utama yang telah ditetapkan: Tauri 2, Rust, Tokio, React, TypeScript strict, Vite, SQLite, SQLx, Serde, dan YAML. Library tambahan harus dievaluasi sebelum digunakan.

## 5. Tahapan implementasi

### Fase 0 — Tutup keputusan dan siapkan baseline teknis

**Cakupan:** Jawab D-01 sampai D-10 sejauh berdampak pada MVP; dokumentasikan architecture decision; tetapkan state lifecycle, schema/config versioning, kebijakan default keamanan, strategi credential OS, batas log, dan matriks platform. Inspeksi dependency serta tooling yang tersedia sebelum memilih library.

**Ketergantungan:** Tidak ada; prasyarat semua fase implementasi.

**Kriteria penerimaan:**

- Lokasi spesifikasi kanonis dan prioritas kebutuhan YAML/tunnel disepakati.
- Keputusan arsitektur menjelaskan batas domain/application/infrastructure/UI, IPC, persistence, adapter, dan isolasi platform.
- Keputusan security menetapkan perilaku shell, path boundary, secret provider/failure, review konfigurasi, dan proses cleanup.
- Nilai default readiness, timeout, concurrency, log retention, serta dependency failure tercatat; nilai yang belum disepakati tetap menjadi blocker, bukan asumsi tersembunyi.

### Fase 1 — Bootstrap aplikasi dan fondasi domain/persistence

**Cakupan:** Buat kerangka Tauri 2 dan frontend React/TypeScript; domain Project dan Service; typed application contracts/IPC; repository SQLite dengan migration versioned; konfigurasi project/service bertipe, validasi, versioning; create/edit/select/remove project tanpa menghapus direktori sumber.

**Ketergantungan:** Fase 0.

**Kriteria penerimaan:**

- Aplikasi dapat dibangun dan dijalankan pada Windows sebagai baseline.
- Pengguna dapat membuat, mengubah, memilih, dan menghapus entri project; penghapusan tidak menyentuh source directory.
- Metadata dan konfigurasi bertahan setelah restart aplikasi.
- Schema/malformed input/field keamanan tak dikenal ditolak dengan error terstruktur; migration failure tidak menghapus database.
- IPC tidak menyediakan operasi generik untuk menjalankan perintah atau membaca/menghapus sembarang file.

### Fase 2 — Process adapter, lifecycle individual, dan log pipeline

**Cakupan:** Eksekusi native dengan executable/args terpisah, working directory tervalidasi, environment eksplisit, process identity, stdout/stderr reader, bounded channels/buffer, typed error, start/stop/restart layanan tunggal, exit code, timeout, cancellation, serta log persisten dengan redaction, rotasi, retention, dan metadata timestamp/project/service.

**Ketergantungan:** Domain/config contracts dari Fase 1 dan keputusan cleanup/timeout dari Fase 0.

**Kriteria penerimaan:**

- Layanan dapat start/stop/restart dan memperlihatkan state proses serta readiness terpisah.
- Aplikasi menangani executable hilang, working directory invalid, startup failure/timeout, crash, shutdown timeout, cancellation, dan exit code.
- Tidak ada duplikasi start untuk layanan yang sama; hanya proses yang dikelola DevDeck dapat dihentikan.
- stdout dan stderr tetap terpisah; output berukuran besar tidak memblokir proses atau membuat buffer tak terbatas.
- Secret telah diredaksi sebelum persistent logging; log dibatasi dan mengikuti retention yang diputuskan.
- Tidak ada implicit shell expansion atau fallback ke command string.

### Fase 3 — Orchestration dan state machine

**Cakupan:** Dependency graph, validasi cycle, start selected/Run All, parallel start untuk layanan independen, sequential start untuk dependensi, propagation kegagalan, Stop All dalam urutan aman, graceful shutdown, duplicate prevention, concurrency limits, dan aturan restart yang disepakati.

**Ketergantungan:** Fase 2 dan state transition/default dari Fase 0.

**Kriteria penerimaan:**

- Graph cycle ditolak sebelum eksekusi dengan error yang mengidentifikasi layanan terkait.
- Layanan independen berjalan paralel dalam batas yang ditentukan; dependensi berjalan lebih dahulu.
- Kegagalan dependency menghentikan atau menandai dependent sesuai policy yang disepakati.
- Stop All hanya menghentikan proses milik DevDeck dan mengakhiri tree secara aman.
- Concurrent start/stop/restart tidak menghasilkan state invalid atau proses ganda.
- Process exit yang tidak diharapkan tercatat dan diteruskan ke status/diagnostics.

### Fase 4 — Dashboard, project/service UI, dan log viewer

**Cakupan:** Layout sidebar/dashboard, project selector dan forms, service list/detail/actions, global Run All/Stop All, status state/readiness, typed frontend IPC service, event subscriptions dengan cleanup, serta console log read-only.

**Ketergantungan:** IPC dan use cases Fase 1–3; tokens/components mengikuti `spec/DESIGN.md`.

**Kriteria penerimaan:**

- UI menampilkan nama/status project, jumlah layanan aktif/gagal, kontrol global, service list, dan execution events terbaru.
- Status dapat dibedakan tanpa hanya mengandalkan warna; label dan indikator konsisten.
- Log viewer mendukung stdout/stderr, timestamp, ANSI aman, search/filter, auto-scroll toggle, clear visible output, copy, wrapping, dan output besar.
- Log output tidak dirender sebagai HTML dan tidak dapat mengeksekusi escape/script content.
- UI menampilkan loading, empty, error, success, dan feedback operasi; keyboard/focus/label/reduced motion didukung.
- Layout tetap usable pada ukuran jendela kecil tanpa horizontal overflow yang tidak perlu.

### Fase 5 — Health checks, port validation, diagnostics, dan history

**Cakupan:** Process-alive, TCP, dan HTTP health check MVP; deteksi konflik port; failure classification; diagnostic evidence/excerpts dan suggested action read-only; execution history; port/status/health di UI.

**Ketergantungan:** Fase 2–4 dan keputusan interval/retry/readiness dari Fase 0.

**Kriteria penerimaan:**

- UI/core membedakan process running dari service ready.
- TCP/HTTP check timeout, failure, dan success tercatat dengan affected service.
- Konflik port terdeteksi sebelum startup bila konfigurasi memungkinkan, dan error menjelaskan port/service terkait.
- Diagnostics membedakan confirmed fact, observed symptom, possible cause, dan suggested action.
- Diagnosis tidak mengubah konfigurasi, menjalankan command, menghapus file, atau mengirim log eksternal.
- Execution history menyimpan hasil relevan tanpa secret dan tersedia setelah restart.

### Fase 6 — Secure credential integration dan SSH tunnel

**Cakupan:** Credential provider OS melalui adapter; secret references; SSH local/remote/dynamic forwarding; host key verification; validasi host/port; local bind `127.0.0.1` sebagai default; health/reconnect policy; credential reference; status/exposure dan error di UI.

**Ketergantungan:** Fase 0 untuk D-04/D-06 dan keputusan credential; Fase 2 untuk lifecycle/logging; Fase 4 untuk UI.

**Kriteria penerimaan:**

- Secret hanya disimpan di OS credential storage yang disetujui dan tidak pernah di YAML, SQLite biasa, event, log, atau pesan error.
- Kegagalan secure provider menghentikan operasi dengan aman; tidak ada fallback plaintext.
- SSH tidak menonaktifkan host key verification; mismatch menghasilkan warning dan tidak diteruskan otomatis.
- Tunnel hanya bind ke loopback secara default; binding jaringan memerlukan izin eksplisit dan terlihat oleh pengguna.
- Tunnel dapat start/stop, memvalidasi port, melaporkan kegagalan, dan menerapkan reconnect policy yang telah disetujui.
- Tidak ada perubahan otomatis pada `~/.ssh/config` atau `known_hosts`.

### Fase 7 — Konfigurasi import/export dan saran diagnostik P1

**Cakupan:** Hanya setelah batas P1 dikonfirmasi: YAML import/export dengan schema/version validation, preview dan review sebelum eksekusi, secret references saja; saran diagnostik berdasarkan bukti tanpa automatic remediation.

**Ketergantungan:** Fase 1, 5, dan keputusan D-03.

**Kriteria penerimaan:**

- Import malformed/unknown security-sensitive field ditolak secara fail-safe dan memberi error yang dapat ditindaklanjuti.
- Import tidak menjalankan layanan. Pengguna dapat meninjau executable, args, shell mode, tunnel exposure, serta permission sebelum menjalankan.
- Export tidak menyertakan secret value atau environment snapshot.
- Hasil saran ditandai sebagai kemungkinan, menyertakan bukti, dan tidak melakukan tindakan otomatis.

### Fase 8 — Stabilitas lintas platform dan rilis MVP

**Cakupan:** Validasi dan implementasi process tree cleanup per Windows/Linux/macOS; secure storage provider per OS; path/junction/symlink rules; packaging/build validation; regression, resource, UX, dan security gates.

**Ketergantungan:** Fase 1–6 untuk MVP; Fase 7 hanya bila P1 diputuskan masuk rilis.

**Kriteria penerimaan:**

- Windows MVP lolos seluruh skenario lifecycle dan security yang berlaku.
- Linux dan macOS lolos process, filesystem, credential-provider, dan UI checks sebelum rilis stabil lintas platform.
- Cleanup diuji menggunakan mekanisme OS yang sesuai dan tidak bergantung pada kill berdasarkan nama executable.
- Build/package dapat direproduksi melalui toolchain yang dipilih; seluruh dependency dan lisensi ditinjau.
- Batasan platform/provider dan fitur yang belum tersedia dilaporkan jelas.

### Pekerjaan setelah MVP

Docker adapter, plugin architecture/marketplace, AI diagnostics, remote desktop, cloud deployment/sync, kolaborasi, dan cloud/CI features tetap di luar MVP. Fitur hanya dimulai dengan persetujuan scope, threat review, dan kebutuhan arsitektur yang jelas. Auto-update memerlukan signing, source verification, integrity check, serta rollback aman sebelum implementasi.

## 6. TODO implementasi

Checklist ini melacak pekerjaan yang perlu dibuat. Tandai selesai setelah implementasi dan acceptance criteria fase terkait diverifikasi.

### Fase 0 — Keputusan dan baseline

- [x] Tetapkan nama produk: DevDeck.
- [ ] Konfirmasi lokasi dan nama dokumen spesifikasi kanonis serta batas fitur MVP.
- [ ] Dokumentasikan keputusan arsitektur, IPC, state lifecycle, schema konfigurasi, dan isolasi platform.
- [ ] Tetapkan default timeout, readiness, concurrency, restart, serta retensi log.
- [ ] Evaluasi tooling dan dependency yang dibutuhkan sebelum menambah library.

### Fase 1 — Fondasi aplikasi

- [x] Bootstrap Tauri 2, Rust/Tokio, React, TypeScript strict, Vite, dan Tailwind CSS 4.
- [x] Buat model domain Project dan Service serta kontrak error/adapter.
- [x] Buat use case validasi project dan batas typed IPC Rust/TypeScript.
- [x] Buat SQLite repository dan migration versioned.
- [x] Buat konfigurasi bertipe, versioned, dan tervalidasi.
- [x] Buat operasi create/edit/select/remove project tanpa menghapus source directory.

### Fase 2 — Proses dan log

- [x] Buat native process adapter dengan executable/args terpisah.
- [x] Buat validasi working directory, environment, dan executable.
- [x] Buat lifecycle layanan individual, process identity, timeout, cancellation, dan exit handling.
- [x] Buat stdout/stderr streaming dengan bounded channel dan buffer.
- [x] Buat log persistence, redaction, rotation, retention, dan metadata.
- [x] Buat process tree cleanup yang sesuai OS dan hanya menargetkan proses terkelola. (Baru diuji di Windows; Linux/macOS belum diuji.)

### Fase 3 — Orchestration

- [x] Buat dependency graph dan validasi cycle. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat start selected/Run All dengan urutan dependensi dan batas parallelism. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat failure propagation dan policy restart yang disepakati. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat Stop All dengan graceful shutdown dan urutan dependensi yang aman. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Lindungi transisi lifecycle dari start/stop/restart bersamaan. (Baru diuji di Windows; Linux/macOS belum diuji.)

Catatan startup: application core menyediakan `ProjectOrchestrator::start_selected` dan `run_all`. Selected services menyertakan dependency transitif tanpa duplikasi; Run All melewati service nonaktif. Selected service atau dependency yang nonaktif ditolak sebelum startup. Caller menyimpan satu orchestrator per project dan menetapkan batas parallelism, timeout per service, serta kebijakan eksplisit `DependencyReadiness::ProcessRunning` melalui `StartOptions`. Kebijakan ini memeriksa state proses tanpa menyatakan service Ready; readiness TCP/HTTP tetap pada Fase 5. Integrasi kontrol IPC/UI mengikuti Fase 4.

Jika startup gagal, scheduler menghentikan antrean baru dan menunggu operasi yang sudah berjalan. Error menyertakan hasil startup parsial dan service yang belum dimulai. Proses yang berhasil dimulai tetap dikelola; hanya dependent yang kehilangan dependency yang dihentikan sesuai policy berikut. Pembatalan menggunakan `CancellationToken` agar operasi aktif dapat menyelesaikan penanganan cancellation.

Policy failure propagation dan restart yang disepakati:

- Dependency yang gagal atau keluar membuat dependent transitif yang telah diminta melalui orchestrator dihentikan dalam urutan topologi terbalik. Core menandainya `Failed` dengan penyebab `DependencyFailed`; service independen yang sedang berjalan tetap berjalan.
- Default setiap service adalah `RestartPolicy::Manual`. `set_restart_policy` mengaktifkan `OnFailure` secara eksplisit per service, maksimal tiga percobaan restart dengan jeda satu detik. Startup error dan exit gagal dapat memicu retry; exit normal, stop manual, dan cancellation tidak memicu restart otomatis.
- Batas percobaan tidak direset ketika proses sempat `Running` atau policy diganti. Start/restart manual mereset anggaran service dalam rencana start beserta dependency yang diperlukan. Dependent yang dihentikan tetap menunggu start manual meskipun dependency sudah pulih.
- `restart_selected` menghentikan dependent terlebih dahulu, lalu mengganti proses yang dipilih. Dependency sehat digunakan kembali. Cleanup runtime lama harus berhasil sebelum proses pengganti dibuat; cleanup gagal menghabiskan percobaan retry tanpa membuat proses baru.
- Shutdown timeout secara default mengikuti startup timeout pada `StartOptions`; caller dapat menetapkannya terpisah melalui `with_shutdown_timeout`. Penyelesaian output capture lama termasuk dalam deadline startup, dengan task tetap dimiliki lifecycle saat timeout atau cancellation.
- `recovery_status` menyediakan jumlah percobaan, dependency yang memblokir, error recovery terakhir, dan seluruh error penghentian dependent. Policy ini merupakan pengaturan sesi application core; schema konfigurasi tersimpan belum berubah.
- Pengawas dimiliki orchestrator dan berhenti melalui `shutdown_supervision` atau saat orchestrator dilepas. `shutdown_supervision` menunggu task pengawas selesai; `stop_all` tetap dapat dipanggil setelah pengawas berhenti.

Catatan Stop All: application core menyediakan `ProjectOrchestrator::stop_all` dengan timeout positif per service dan `CancellationToken`. Operasi menunggu lock project, lalu menghentikan service dalam urutan topologi terbalik melalui lifecycle dan adapter yang sudah ada. Lifecycle mengonfirmasi exit sebelum melanjutkan ke dependency; native adapter mencoba graceful shutdown sebelum force fallback sesuai OS. Service nonaktif yang sudah berjalan dan masih dikelola orchestrator juga dihentikan.

- Jika penghentian dependent gagal atau timeout, dependency transitifnya dipertahankan. Cabang independen tetap diproses. `StopReport` mencatat service yang dihentikan, sudah berhenti, masih tersisa, gagal, atau tertahan beserta dependent penyebabnya; error parsial mempertahankan seluruh penyebab kegagalan.
- Cancellation sebelum memperoleh lock tidak mengubah service. Cancellation setelah operasi dimulai menyelesaikan stop yang sedang berjalan sebelum menghentikan antrean berikutnya dan mengembalikan laporan parsial. Pemanggilan ulang mencoba service yang tersisa tanpa menghentikan ulang service yang sudah berhenti.
- Stop All membatalkan retry otomatis tertunda dan menahan restart untuk seluruh service sampai start/restart manual berikutnya pada service terkait. Policy serta anggaran restart tetap tersimpan. Setelah shutdown parsial, exit normal atau crash pada dependency yang masih aktif tetap menghentikan dependent aktifnya; service yang sudah berhenti tetap `Stopped`.
- Pengujian Windows mencakup urutan dependency bersama, idempotency, kegagalan parsial dan retry, timeout, cancellation, penahanan restart, serta proses native dengan descendant dan proses lain yang tetap berjalan. Pada Windows, proses cooperative boleh memakai force fallback jika sinyal console tidak tersedia. Linux/macOS belum diuji; pencatatan force termination pada execution history mengikuti Fase 5.

Catatan konkurensi lifecycle:

- Operasi project dan recovery memakai lock project yang sama. Permintaan yang bertumpang tindih berjalan sesuai urutan memperoleh lock; operasi yang sedang berjalan menyelesaikan penanganan cancellation sebelum melepas lock.
- Lifecycle memeriksa state, memakai ulang proses yang sudah berjalan, membersihkan runtime gagal, dan memulai pengganti di dalam lock per service. Recovery memeriksa generation serta stop revision setelah memperoleh lock dan memegang lock sepanjang cleanup sampai startup, sehingga retry lama tidak mengganti generasi baru.
- Start yang dibatalkan saat antre segera mengembalikan `Cancelled`. Timeout lifecycle juga membatasi waktu menunggu lock; timeout nol atau tidak terwakili ditolak sebelum state berubah. Timeout antrean tidak mengubah state atau stop revision milik operasi aktif.
- Future start/stop yang terputus menandai operasi belum selesai sebagai `Failed` dengan error yang dapat dicoba ulang. Runtime yang sudah dibuat tetap dimiliki lifecycle untuk cleanup berikutnya. Status memakai mutex sinkron untuk perubahan singkat, termasuk pemulihan saat future dilepas; mutex status tidak ditahan melewati `.await`.
- Tes regresi mencakup enam urutan start/stop/restart yang bertumpang tindih, reuse saat start langsung bertabrakan dengan orchestrator, cancellation, timeout antrean, cleanup gagal, abort Run All, retry generasi lama, serta abort dan penggantian proses native. Tes dengan runtime multithread juga dijalankan di Windows; Linux/macOS belum diuji.

### Fase 4 — Antarmuka utama

- [x] Buat design tokens dan komponen UI reusable sesuai DESIGN. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat sidebar, dashboard, project forms, dan service list/detail. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat typed frontend IPC service dan pembersihan event subscriptions. (CRUD dan event konfigurasi diuji di Windows; kontrak runtime mengikuti kontrol layanan.)
- [x] Buat kontrol layanan dan Run All/Stop All yang mencerminkan state core. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat log viewer read-only dengan filter, search, copy, auto-scroll, dan wrapping. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Tangani ANSI/log tak tepercaya, output besar, keyboard, focus, dan ukuran jendela kecil. (Baru diuji di Windows; Linux/macOS belum diuji.)

Catatan fondasi UI: `src/styles/tokens.css` menyediakan palet monokrom terang/gelap sesuai `spec/DESIGN.md`, warna semantik, tipografi, spacing, ukuran kontrol, radius, focus, motion, dan layer overlay. Tema mengikuti preferensi OS; atribut `data-theme` pada root memberi override eksplisit. Token sekunder untuk teks dan batas kontrol menjaga kontras pada background aplikasi; warna muted dibatasi untuk konten nonaktif.

Komponen bertipe di `src/components/ui` mencakup button/icon button, input/textarea/select dengan label dan validasi, dialog/confirmation dialog, dropdown, tabs, tooltip, status berlabel dan berikon, pesan, empty state, serta loading state. Radix menangani keyboard dan pengelolaan focus pada interaksi kompleks; Lucide menyediakan ikon konsisten. Komponen menerima state dari caller dan tidak menjalankan proses atau mengarang lifecycle service. Panduan token, kontrak props, dependensi, dan contoh penggunaan tersedia pada `src/components/ui/README.md`.

Katalog development dibuka melalui `npm run dev` dan `http://localhost:1420/?components`; contoh memakai state lokal tanpa IPC dan tidak masuk bundle production. Aplikasi utama memakai sidebar, dashboard, daftar project, form project/service, serta panel detail service. UI menggunakan CRUD project yang sudah tersedia; penyimpanan konfigurasi tidak menjalankan layanan.

Verifikasi fondasi mencakup 20 tes browser Microsoft Edge di Windows: label/error/ref, loading/disabled, keyboard, focus trap/restore, confirmation, busy dialog, menu, tabs, tooltip, rendering teks tak tepercaya, reduced motion, tema OS/override, kontras teks, dan ukuran 1280×800, 800×600, serta 360×640. TypeScript/build, inspeksi visual dua tema, pemeriksaan desain mekanis, dan audit dependency juga dijalankan. Integrasi pada jendela Tauri, Linux, dan macOS belum diuji.

Verifikasi workspace menambah 15 tes browser untuk CRUD, validasi, error/retry, respons pemilihan project yang terlambat, argumen persis, environment references, dependency removal, fokus keyboard, dan ukuran 1280/800/360px. Seluruh 35 tes browser lulus, termasuk regresi fokus direktori yang wajib diisi dan pemulihan fokus setelah membatalkan penghapusan. Dashboard, panel service, dan form juga ditinjau secara visual pada dua tema. Pengujian jendela Tauri dilewati sesuai permintaan pengguna; Linux/macOS belum diuji.

Aktivitas proses, PID, last exit, jumlah layanan aktif/gagal, health, dan readiness terhubung ke snapshot application core melalui typed IPC runtime. Readiness mengikuti policy service; execution history mengikuti fase berikutnya. Log viewer membaca output tersimpan dan menerima notifikasi pembaruan. Nilai konfigurasi dan status proses tetap dibedakan; environment values tidak ditampilkan pada panel detail.

Catatan IPC frontend: `src/services/tauri.ts` memetakan nama command ke request/response bertipe. Backend mengirim `devdeck://project-changed` setelah create/update/remove berhasil disimpan, dengan payload versioned yang hanya memuat ID dan jenis perubahan. Frontend memvalidasi payload dan membaca ulang data melalui command; event tidak menjadi sumber konfigurasi ataupun state proses.

Subscription mengembalikan cleanup idempotent yang menonaktifkan callback langsung dan melepas listener meskipun registrasi baru selesai setelah unmount. Loading project tidak menunggu listener; pembacaan ulang setelah registrasi menutup celah perubahan saat setup. Event selama mutation digabungkan menjadi refresh setelah mutation selesai. Kegagalan subscription menyediakan reconnect dan tetap mengizinkan CRUD/refresh manual; kegagalan notifikasi tidak membatalkan write yang sudah tersimpan. Kontrak dan batas perilaku tercatat di `src/services/README.md`.

Verifikasi IPC menambah 10 tes browser untuk pembaruan canonical, pemilihan setelah removal, event selama write, reconnect, payload invalid, Strict Mode, registrasi tertunda, serta cleanup normal/gagal. Total 45 tes browser lulus. Tes IPC Rust memakai runtime uji Tauri dan SQLite nyata tanpa membuka jendela; hasil suite Rust 117 lulus, 0 gagal, 1 helper ignored. TypeScript/build, Clippy `-D warnings`, format file terkait, diff check, pemeriksaan desain, dan audit npm juga lulus; audit tidak menemukan vulnerability. Pengujian tetap terbatas pada Windows.

Catatan kontrol layanan:

- `RuntimeController` menyimpan satu orchestrator per project yang pernah dijalankan. Membaca status tidak menjalankan proses. Command `get_project_runtime` dan `control_project` hanya menerima ID project/service terdaftar serta action bertipe; executable, argument, PID, dan environment tetap berasal dari konfigurasi yang divalidasi core.
- Start menyertakan dependency transitif. Stop individual menghentikan dependent transitif lebih dahulu, mempertahankan dependency serta cabang independen. Restart mengganti selected service dan membiarkan dependent menunggu start manual. Run All melewati service nonaktif; Stop All dapat membatalkan startup aktif dan menunggu cleanup sebelum menghentikan proses tersisa.
- Snapshot versioned menyediakan state, PID aktif, last exit, hasil operasi, error aman, serta kemampuan start/stop/restart/edit dari core. Event `devdeck://runtime-changed` hanya membawa version/revision. Frontend membaca ulang snapshot, menggabungkan notifikasi selama request, mengabaikan respons lama, dan melepas listener saat project berubah atau komponen unmount.
- Default integrasi desktop adalah empat startup paralel, timeout startup 30 detik per service, timeout shutdown 10 detik per service, dependency readiness mengikuti konfigurasi service, dan policy restart manual. Konfigurasi lama mempertahankan ordering berdasarkan proses tanpa mengklaim Ready. Schema konfigurasi tersimpan tetap versi 1.
- Edit/remove konfigurasi ditolak backend selama operation atau proses masih dikelola. Setelah berhenti, penggantian konfigurasi menunggu output capture selesai dan menutup pengawas lama. Adapter yang belum tersedia tetap dapat diedit tanpa menjalankan proses.
- Penutupan aplikasi membatalkan startup, menghentikan semua project yang dikelola, menunggu output capture serta pengawas, lalu mengizinkan exit. Cleanup gagal mempertahankan jendela dan state untuk retry. Integrasi close event dikompilasi; pengujian jendela Tauri interaktif tetap dilewati sesuai permintaan pengguna.
- Regresi baru mencakup stop individual/dependency protection, IPC dengan native process nyata, reuse proses saat start berulang, restart, konfigurasi aktif, cancellation, request bersamaan, abort, hasil parsial, cleanup retry, event bridge tanpa secret, dan output terakhir sebelum shutdown. Total suite Rust: 131 lulus, 0 gagal, 1 helper ignored.
- Lima belas tes browser kontrol memeriksa state authoritative, tombol busy, PID/exit, hasil parsial, Stop All saat startup, error/retry, respons terlambat, reconnect/cleanup, keyboard, dan lebar 1280/800/360px. Total 60 tes browser lulus. Inspeksi visual dua tema, build/typecheck, Clippy, format file terkait, diff check, pemeriksaan desain, dan audit dependency juga dijalankan di Windows. Linux/macOS belum diuji.

Catatan log viewer:

- Navigasi Logs dan tombol View logs pada detail service membuka console individual. Viewer menampilkan timestamp UTC serta label stdout/stderr, filter stream, pencarian literal tanpa membedakan huruf besar/kecil, Copy visible, auto-scroll, dan wrapping. Teks dapat dipilih untuk menyalin kutipan melalui keyboard. Auto-scroll berhenti ketika pengguna menggulir ke output sebelumnya dan dapat diaktifkan kembali secara eksplisit.
- Clear view hanya menyembunyikan entri yang sudah dimuat pada sesi console tersebut. Pembaruan berikutnya menampilkan output baru; refresh tidak memunculkan kembali entri yang disembunyikan. Tidak ada command penghapusan file atau penulisan stdin.
- Command `get_service_logs` memvalidasi pasangan ID project/service melalui application layer dan membaca penyimpanan log yang sudah ada melalui kontrak `ProcessLogReader`. Request tidak menerima path file. Bentuk JSONL tersimpan tetap kompatibel. Pembacaan dibatasi 1 MiB dari maksimal lima file terbaru; response maksimal 500 entri dan 512 KiB konten. Viewer memberi tahu bila jendela dibatasi atau entri rusak dilewati. Search/copy berlaku pada entri yang dimuat.
- Append menunggu write/flush selesai sebelum mengubah revision. Observer aplikasi menggabungkan perubahan log pada interval 500 ms dan mengirim `devdeck://logs-changed` berisi version/revision saja. Frontend membaca snapshot terbaru, menggabungkan notifikasi selama request aktif, mengabaikan respons console lama, dan melepas listener saat console ditutup atau diganti. Error menampilkan retry/reconnect; clipboard yang ditolak menyediakan petunjuk copy melalui keyboard.
- Konten ditampilkan sebagai teks React. Normalisasi per proses/stream mempertahankan metadata gaya ANSI yang diizinkan, membuang control sequences, dan melakukan redaction sebelum persistence. Batas serta verifikasi penguatan dijelaskan pada catatan berikut. Tidak ada dependency baru.
- Enam regresi Rust baru memeriksa urutan file rotasi, batas entri/byte, file besar/parsial/rusak, isolasi ID service, error storage aman, notifikasi setelah output proses native tersimpan, dan penghentian observer. Suite Rust: 137 lulus, 0 gagal, 1 helper ignored. Delapan belas regresi browser memeriksa filter/search, copy/fallback, clear, auto-scroll, wrapping, respons lama, error/reconnect/cleanup, serta ukuran 1280/800/360px pada tema terang/gelap; total 78 tes browser lulus.
- Build/typecheck, Clippy `-D warnings`, Cargo check, format, diff check, inspeksi enam screenshot, dan pemeriksaan desain lulus. Review akhir UI tidak menemukan perbaikan material. Pengujian dilakukan di Windows; jendela Tauri interaktif tetap dilewati sesuai permintaan pengguna. Linux/macOS belum diuji.

Catatan penguatan log/ANSI dan interaksi:

- `ProcessOutputCapture` dimiliki task capture lifecycle. Normalizer terpisah untuk stdout/stderr mempertahankan UTF-8 parsial, parser escape, gaya, dan redaction selama satu generasi proses; restart mendapat state baru. Sink uji lama tetap memakai kontrak persist yang tersedia. Tidak ada registry parser global atau task latar baru.
- Baris selesai setelah newline atau carriage return; CRLF menjadi satu newline. Baris tanpa newline ditahan sampai EOF, lalu output terakhir dipersist sebelum capture selesai. Batas buffer baris adalah 64 KiB; baris melebihi batas diganti pemberitahuan omission. Penghitungan offset gaya berjalan linear pada jumlah teks, termasuk banyak baris pendek. Byte yang hilang pada antrean native menghasilkan pemberitahuan loss dan memutus baris parsial.
- ANSI SGR mendukung 16 warna foreground, bold, dan underline. Warna memakai palet tema dengan kontras teks minimal 4,5:1. Background, conceal, blink, inverse, hyperlink, clipboard, cursor, dan terminal commands tidak diaktifkan. OSC/DCS/APC/PM/SOS serta C0/C1 berbahaya dibuang, termasuk saat terbelah antar-chunk. Bidi formatting controls dibuang; huruf RTL/CJK, emoji, serta ZWNJ tetap dipertahankan. Sequence yang tidak selesai tetap disuppress sampai terminator/EOF.
- Redaction memeriksa sensitive field, Bearer, literal sensitif yang diketahui, quoted value ber-escape/multiline, dan blok private key sebelum persistence. Baris yang berubah karena redaction kehilangan gaya agar offset lama tidak menunjuk konten pengganti. Pembacaan ulang memvalidasi file/ID/metadata; pola sensitif yang melintasi entri legacy menyebabkan jendela stream tersebut disembunyikan. File lama tidak ditulis ulang.
- JSONL menerima field opsional `ansiStyles` dengan rentang UTF-16 serta style bertipe; file tanpa field tersebut tetap terbaca. Maksimal 128 rentang per entri dan 1.024 per snapshot. Metadata invalid kembali menjadi teks polos. Batas snapshot tetap 500 entri/512 KiB dengan scan 1 MiB; satu entri yang ditampilkan dibatasi 16 KiB dan 256 newline. Truncation tidak menghapus isi file asli.
- Frontend memvalidasi bentuk response, ukuran, pasangan ID, duplicate event ID, karakter kontrol, serta rentang gaya sebelum rendering. Tidak ada HTML, URL, class, atau CSS dari output yang diinterpretasikan. Copy menghasilkan teks polos. Entri yang tidak berubah mempertahankan identity dan memakai komponen memo, sehingga pembaruan live tidak mengganti node teks yang sedang dipilih. Seleksi teks menjeda auto-scroll.
- Ctrl/Cmd+F memfokuskan pencarian dalam viewer; Escape menghapus pencarian dan kembali ke output. Arrow/Page/Home/End menggulir console; Ctrl/Cmd+End melanjutkan follow. Tab tetap keluar dari console. Refresh memakai `aria-disabled` dengan guard agar fokus tidak hilang selama request. Pergantian service mempertahankan kontrol aktif; penghapusan console mengembalikan fokus ke heading. Layout filter dibuat rapat pada jendela pendek, dengan console scrollable minimal 160px dan tanpa overflow horizontal workspace.
- Sepuluh regresi Rust baru mencakup seluruh boundary UTF-8/SGR, terminal command/bidi, credential/private key, baris/style flood, stream/restart/EOF, byte loss, legacy redaction, metadata/batas display, proses native dengan ANSI terbelah, dan output native 4 MiB. Suite Rust: 147 lulus, 0 gagal, 1 helper ignored; 15 tes log terfokus dijalankan ulang setelah perbaikan offset dan semuanya lulus.
- Sembilan belas regresi browser baru memeriksa ANSI/text/copy, penolakan payload rusak/besar/duplicate, keyboard/focus, selection saat append, jendela 500 entri yang terus berganti, layout 1280×800/800×600/360×640 pada dua tema, dan kontras 16 warna ANSI. Total 97 tes browser lulus. Build/typecheck, Cargo check, Clippy `-D warnings`, format, diff check, pemeriksaan desain, serta inspeksi screenshot awal halaman dan console pada enam kombinasi ukuran/tema dijalankan. Pengujian Windows; jendela Tauri interaktif tetap dilewati sesuai permintaan pengguna. Linux/macOS belum diuji.

### Fase 5 — Health dan diagnostics

- [x] Buat process-alive, TCP, dan HTTP health checks. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [x] Buat port conflict detection dan status readiness. (Baru diuji di Windows; Linux/macOS belum diuji.)
- [ ] Buat failure classification dan diagnostics read-only berbasis bukti.
- [ ] Buat execution history tanpa secret.

Catatan health checks:

- Konfigurasi service menerima `healthCheck` opsional untuk process-alive, TCP, atau HTTP/HTTPS. Form service menyediakan target, expected HTTP status, interval, timeout, serta jumlah failure retries. Pengeditan mempertahankan konfigurasi; memilih None menonaktifkan pemeriksaan. Konfigurasi lama tanpa field tersebut tetap terbaca dengan schema version 1.
- Core menolak unknown fields, target invalid, port nol, path dengan query/fragment, serta batas di luar interval 100–3.600.000 ms, timeout 10–60.000 ms, dan retries 0–10. HTTP memakai GET dengan exact expected status 200–599, tanpa redirect, proxy, custom headers, atau credentials. Body response tidak dibaca. Reqwest yang sudah menjadi dependency transitif kini dipakai langsung dengan rustls untuk HTTPS dan certificate verification aktif.
- Monitor mengikuti lifecycle proses, membatasi delapan probe bersamaan, dan menunggu interval setelah setiap hasil. Kegagalan dalam toleransi retries memberi Degraded; kegagalan berikutnya memberi Unhealthy. Hasil sukses memulihkan Healthy dan mereset hitungan. Stop/exit/restart membatalkan probe; generation guard menolak hasil proses lama. Health gagal tidak menjalankan restart atau menghentikan proses.
- Snapshot runtime menyediakan state Unknown/Healthy/Degraded/Unhealthy, timestamp, consecutive failures, dan issue code aman. Perubahan health memakai revision/event runtime yang sudah ada. UI menampilkan health dan detail pemeriksaan dari core. Readiness dan dependency kini mengikuti policy per-service sesuai catatan startup berikut.
- Empat belas regresi Rust baru memeriksa validasi, kompatibilitas YAML/SQLite, proses native nyata, TCP sukses/refusal, HTTP status/redirect/body, timeout, cancellation koneksi aktif, degradasi/pemulihan, exit/restart/stop, serta error IPC tanpa endpoint atau secret. Suite Rust lengkap: 161 lulus, 0 gagal, 1 child-process helper ignored. Sebelas tes browser baru memeriksa form tiap probe, preservation/removal, validasi/fokus, update health authoritative, dan layout dua tema pada 1280×800/800×600/360×640; total 108 tes browser lulus.
- Build frontend/typecheck, build native Rust, Clippy `-D warnings`, format, diff check, pemeriksaan desain mekanis, dan inspeksi screenshot lulus. Verifikasi dilakukan di Windows. Linux/macOS, pengujian health pada jendela Tauri interaktif, serta endpoint HTTPS nyata belum diuji.

Catatan port conflict dan readiness:

- Service menerima `ports` opsional, maksimal 32 deklarasi TCP dengan IP literal dan port 1–65535, serta `readinessPolicy`: Not checked, Process running, atau Health check. Core menolak port nol/overlap, policy invalid, unknown fields, dan health-check readiness tanpa health check. Field yang kosong/default tidak ditulis; konfigurasi lama tetap terbaca dengan schema version 1 tanpa perubahan perilaku dependency otomatis.
- Adapter native memeriksa bind sebelum spawn, dengan address reuse nonaktif dan probe yang tidak membuka listener. Windows membaca tabel listener IPv4/IPv6 yang dibatasi 4 MiB/empat percobaan, ditambah exclusive binding, karena bind spesifik dapat berhasil saat listener wildcard aktif. Implementasi platform tersebut terisolasi di infrastructure. IPv4-mapped IPv6 dinormalisasi; wildcard IPv6 dianggap mencakup IPv4 secara konservatif.
- Klaim alamat dimiliki preparation/runtime dan mencakup seluruh project dalam aplikasi. Klaim mencegah startup paralel pada alamat tumpang tindih; kegagalan/abort preparation, stop terkonfirmasi, dan exit melepaskan resource. Socket probe ditutup tepat sebelum spawn. Proses eksternal masih dapat mengambil port pada celah handoff tersebut; bind proses dan health check tetap otoritatif. Deteksi terbatas pada TCP yang dideklarasikan; target health tidak dianggap otomatis sebagai local listen port. Tidak ada penghentian proses lain atau perubahan firewall.
- Health-check readiness menunggu Healthy dalam sisa deadline startup sebelum menyelesaikan start dan menjadwalkan dependent. Snapshot membedakan Not checked/Waiting/Ready/Not ready dari process state dan health. Timeout memberi kode `readiness_timeout`, mempertahankan proses dan kontrol cleanup; hasil health berikutnya dapat memulihkan Ready. Stop All membatalkan wait, restart menunggu generasi baru, dan dependency diperiksa ulang sebelum/sesudah dependent start. Health yang menurun setelah startup tidak otomatis menghentikan dependent yang sudah berjalan.
- Form menyediakan deklarasi port serta policy; list/detail menampilkan readiness authoritative dan alamat konflik dari core melalui IPC/event yang ada. Penyimpanan tidak menjalankan pemeriksaan/proses. Socket2 yang sudah transitif kini dipakai langsung; lockfile hanya menambah dependency edge aplikasi. Tidak ada migration database.
- Dua puluh tiga regresi Rust baru mencakup validasi/roundtrip lama dan baru, wildcard IPv4/IPv6, tabel Windows rusak/besar, reservasi parsial, native cleanup, native delayed bind/dependency gate, timeout/recovery, cancellation/abort/Stop All, automatic restart, serta IPC/error aman. Suite lengkap: 184 lulus, 0 gagal, 1 child-process helper ignored.
- Tiga belas tes browser baru memeriksa editing/preservation/removal, validasi, save failure/retry, readiness/error authoritative, fokus keyboard, dan ukuran 1280×800/800×600/360×640 pada dua tema. Seluruh 121 tes browser lulus dalam tiga kelompok. Build frontend/typecheck, build native Rust, Clippy `-D warnings`, format, diff check, pemeriksaan desain, dan inspeksi screenshot lulus di Windows. Linux/macOS serta jendela Tauri interaktif belum diuji.

### Fase 6 — Credential dan SSH

- [ ] Buat secure credential provider adapter untuk platform yang disetujui.
- [ ] Buat resolusi secret references tanpa plaintext fallback.
- [ ] Buat SSH local/remote/dynamic forwarding dengan host key verification.
- [ ] Terapkan loopback binding default, port validation, status, dan reconnect policy.
- [ ] Tampilkan exposure dan error tunnel di UI.

### Fase 7 — P1 setelah scope disetujui

- [ ] Buat YAML import/export dengan schema/version validation.
- [ ] Buat preview/review konfigurasi sebelum eksekusi; import tidak menjalankan layanan.
- [ ] Buat saran diagnostik tanpa automatic remediation.

### Fase 8 — Stabilitas dan rilis

- [ ] Validasi process cleanup, filesystem, dan secure storage di Windows.
- [ ] Validasi serta isolasi implementasi platform Linux dan macOS.
- [ ] Jalankan test lifecycle, security, resource, UI, dan regression lintas platform.
- [ ] Verifikasi format, lint, typecheck, unit/integration tests, build, dependency, dan lisensi.
- [ ] Catat batasan platform dan fitur yang belum tersedia.

## 7. Strategi testing dan validasi

Test ditambahkan bersama tiap fase pada lapisan domain, application, infrastructure, IPC, dan UI. Test harus membuktikan perilaku; test integrasi kritis tidak boleh hanya memock perilaku yang sedang diverifikasi.

### Unit dan contract tests

- Validasi konfigurasi typed/schema/version, field tidak dikenal, tipe salah, port, environment reference, executable, dan dependency graph/cycle.
- State transition yang sah/tidak sah, readiness terpisah dari process state, failure propagation, ordering, concurrency limit, dan restart policy.
- Error mapping terstruktur mempertahankan penyebab tanpa membocorkan internal sensitif.
- Typed adapter, IPC request/response, dan event payload.

### Integration tests

- SQLite migrations/repository, transaction behavior, restart persistence, malformed DB/config, dan migration failure tanpa data loss otomatis.
- Process lifecycle nyata untuk missing executable, invalid working directory, port conflict, startup failure, unexpected exit, dependency failure, startup/shutdown timeout, cancellation, process tree cleanup, output besar, dan start/stop bersamaan.
- Log persistence, stdout/stderr distinction, rotation/retention, redaction sebelum storage, serta perilaku storage failure.
- TCP/HTTP checks, timeout, port validation, SSH host-key/forwarding behavior sesuai adapter yang dipilih.
- IPC invalid payload/authorization, event cleanup, dan scope operasi filesystem.

### Security tests

- YAML malformed/unknown field, command injection argument, shell mode explicit, executable/path validation, dan konfigurasi tidak dijalankan saat import.
- Path traversal, canonical path, symlink/junction escape, project root invalid, unauthorized path, serta race/file replacement.
- Duplicate process prevention, process identity/PID reuse handling, cleanup hanya untuk process terkelola, dan output berlebihan.
- Secret reference resolution, redaction berdasarkan nama maupun pola, provider failure, secret non-persistence, serta tidak bocor melalui errors/events/diagnostics.
- Invalid/unauthorized IPC, untrusted HTML/ANSI/binary log rendering, network binding default, SSH host-key mismatch, dan credential handling.
- Verifikasi tidak ada telemetry, remote control server, atau insecure fallback aktif secara default.

### Frontend, desain, dan platform checks

- TypeScript strict, lint/typecheck, UI tests untuk state/loading/error/actions dan event subscription cleanup.
- Keyboard-only navigation, visible focus, semantic labels, contrast, reduced motion, status non-color, resize layout, dan log rendering berukuran besar.
- Jalankan process/filesystem/security integration suite pada Windows, Linux, dan macOS. Isolasi platform-specific implementation pada infrastructure.
- Pada setiap pull request, jalankan format, lint, typecheck, unit tests, integration tests yang relevan, dan build. Jangan laporkan hasil yang belum dijalankan.

## 8. Definition of Done

Sebuah fase selesai hanya jika kriteria penerimaannya lulus, test relevan benar-benar dijalankan, dan perubahan telah direview terhadap arsitektur serta keamanan.

MVP siap dinyatakan selesai ketika:

1. Pengguna dapat membuat project dan beberapa service dengan command/working directory tervalidasi.
2. Konfigurasi dan history yang diperlukan bertahan setelah aplikasi dimulai ulang.
3. Dependency tervalidasi; Run All mengikuti urutan/parallelism yang ditentukan dan melaporkan failure.
4. Pengguna melihat log live per service, status proses/readiness, dan hasil diagnostik yang berbasis bukti.
5. Stop All membersihkan hanya process tree yang dikelola DevDeck secara aman.
6. Health check TCP/HTTP, konflik port, serta SSH MVP tersedia sesuai keputusan scope.
7. Tidak ada secret plaintext, implicit shell execution, unrestricted frontend/IPC access, atau log output sebagai HTML.
8. Resource dibatasi; cancellation, timeout, high-volume logs, dan konkurensi ditangani.
9. UI memenuhi acceptance criteria desain dan aksesibilitas yang berlaku.
10. Windows MVP tervalidasi; Linux dan macOS tervalidasi sebelum rilis stabil lintas platform.
11. Format, lint, typecheck, unit, integration, security, dan build checks yang relevan lulus.
12. Diff hanya memuat perubahan terkait, dependency baru telah dievaluasi, limitations dicatat, dan tidak ada TODO kritis yang diklaim selesai.
