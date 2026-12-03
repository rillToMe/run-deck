# SECURITY.md

**Project:** DevDeck  
**Document Version:** 1.0.0  
**Status:** Engineering Security Policy

---

## 1. Purpose

Dokumen ini menetapkan standar keamanan yang wajib dipatuhi selama pengembangan dan pemeliharaan DevDeck.

DevDeck merupakan desktop application yang memiliki kemampuan untuk:

- Menjalankan dan menghentikan proses lokal.
- Mengeksekusi executable dan command.
- Mengelola environment variables.
- Membuka dan mengelola SSH tunnels.
- Membaca serta menyimpan konfigurasi proyek.
- Mengakses filesystem berdasarkan izin pengguna.
- Memantau proses dan membaca output aplikasi.
- Menyimpan informasi proyek dan execution history.

Kemampuan tersebut memberikan DevDeck akses yang cukup besar terhadap lingkungan development pengguna.

Karena itu, setiap implementasi wajib menerapkan prinsip **least privilege, explicit authorization, secure defaults, defense in depth, dan fail-safe behavior**.

Security bukan alasan untuk menghambat fungsionalitas, tetapi tidak boleh dikorbankan demi kemudahan implementasi.

## 2. Core Security Principles

### 2.1 Least Privilege

DevDeck hanya boleh menggunakan izin dan hak akses yang benar-benar diperlukan.

Rules:

- Jangan menjalankan DevDeck menggunakan Administrator atau root secara default.
- Jangan meminta elevated permission tanpa kebutuhan teknis yang jelas.
- Jangan memberikan akses filesystem secara unrestricted kepada frontend.
- Jangan memberikan akses jaringan atau process control yang tidak diperlukan.
- Jangan menggunakan hak akses yang lebih tinggi hanya untuk menghindari permission error.

Jika suatu operasi membutuhkan privilege tambahan, jelaskan alasannya dan minta persetujuan pengguna.

### 2.2 Secure by Default

Seluruh fitur harus menggunakan konfigurasi paling aman sebagai kondisi awal.

Contoh:

- Shell execution dinonaktifkan secara default.
- Remote access dinonaktifkan secara default.
- Tidak ada server kontrol jaringan yang otomatis dibuka.
- Tidak ada telemetry atau data transmission tanpa persetujuan.
- Secret tidak pernah disimpan sebagai plaintext.
- Tidak ada automatic execution terhadap konfigurasi proyek yang belum dipercaya.

### 2.3 Explicit Authorization

Operasi yang memiliki dampak signifikan harus memerlukan konfigurasi atau persetujuan eksplisit.

Termasuk:

- Menjalankan arbitrary shell commands.
- Mengakses direktori di luar project root.
- Mengubah konfigurasi sistem.
- Menggunakan elevated privileges.
- Menghapus data persisten.
- Mengirim informasi ke layanan eksternal.
- Menjalankan script dari sumber yang belum dipercaya.

Jangan menganggap bahwa membuka sebuah proyek berarti pengguna telah menyetujui semua tindakan yang didefinisikan di dalam konfigurasi proyek tersebut.

### 2.4 Defense in Depth

Jangan bergantung pada satu lapisan keamanan.

Validasi harus dilakukan pada beberapa lapisan:

1. Frontend input validation.
2. Backend command validation.
3. Domain-level authorization.
4. Filesystem and process-level restrictions.
5. Operating system permission boundaries.

Frontend validation tidak pernah menggantikan backend validation.

## 3. Threat Model

DevDeck harus mempertimbangkan ancaman berikut.

| Threat | Potential impact |
|---|---|
| Malicious project configuration | Arbitrary command execution |
| Malicious dependency or executable | Local compromise |
| Secret leakage | Credential compromise |
| Path traversal | Unauthorized file access |
| Process injection or hijacking | Unauthorized process control |
| Malicious log output | UI injection or misleading diagnostics |
| Compromised SSH credentials | Remote system compromise |
| Insecure IPC | Unauthorized application operations |
| Dependency supply-chain attack | Application compromise |
| Resource exhaustion | Application instability or denial of service |
| Unsafe auto-update | Execution of malicious application versions |

Security implementation harus mempertimbangkan bahwa konfigurasi proyek, command output, file, dan external tool output dapat berasal dari sumber yang tidak dipercaya.

## 4. Process Execution Security

Process execution merupakan salah satu bagian paling sensitif dalam DevDeck.

### 4.1 Command Execution

Default execution harus menggunakan executable dan argument secara terpisah.

Contoh yang direkomendasikan:

```rust
Command::new("bun")
    .args(["run", "dev"])
    .current_dir(project_path);
```

Hindari membangun command melalui string concatenation.

Contoh yang tidak direkomendasikan:

```rust
Command::new("sh")
    .arg("-c")
    .arg(user_supplied_command);
```

Rules:

- Jangan menggabungkan user input langsung ke shell command.
- Jangan menggunakan shell execution jika native process execution sudah mencukupi.
- Jangan melakukan implicit shell expansion.
- Jangan melakukan implicit environment variable expansion pada command.
- Jangan menjalankan executable berdasarkan nama atau path yang belum divalidasi.
- Jangan mengubah argument menjadi command string untuk dieksekusi ulang.
- Jangan mengabaikan working directory yang telah dikonfigurasi.
- Jangan menggunakan executable dari direktori temporary secara otomatis.

### 4.2 Explicit Shell Mode

Jika shell execution benar-benar diperlukan:

- Harus menjadi mode terpisah dan eksplisit.
- Pengguna harus mengetahui shell yang digunakan.
- Konfigurasi shell harus divalidasi.
- Command harus ditampilkan sebelum dijalankan.
- Jangan menganggap shell yang dikonfigurasi selalu aman.
- Jangan menyembunyikan shell invocation di balik adapter lain.

Shell mode tidak boleh menjadi default untuk custom services.

### 4.3 Process Lifecycle

Setiap process harus memiliki lifecycle management yang jelas.

Wajib:

- Mencegah duplicate process instance.
- Melacak PID dan process identity.
- Memantau process exit.
- Menangani startup timeout.
- Menangani shutdown timeout.
- Mendukung cancellation.
- Membersihkan child processes saat shutdown.
- Menangani orphan process.
- Memvalidasi bahwa PID masih mengacu pada process yang benar sebelum melakukan tindakan terhadapnya.

Jangan hanya mengandalkan PID tanpa mempertimbangkan kemungkinan PID reuse.

### 4.4 Process Termination

- Stop hanya boleh menargetkan process yang dikelola DevDeck.
- Jangan menghentikan process berdasarkan nama executable secara global.
- Jangan menggunakan broad process-kill commands.
- Process tree cleanup harus menggunakan mekanisme OS yang sesuai.
- Force termination harus menjadi fallback setelah graceful shutdown gagal.
- Force termination harus tercatat dalam execution history.

Jangan pernah mengimplementasikan Stop All sebagai perintah untuk menghentikan seluruh process yang berjalan pada sistem pengguna.

### 4.5 Resource Limits

Process management harus mempertimbangkan resource exhaustion.

- Batasi jumlah concurrent startup operations.
- Batasi ukuran in-memory log buffer.
- Gunakan bounded channels untuk output streaming.
- Tangani process yang menghasilkan output berlebihan.
- Hindari blocking operation pada async runtime.
- Gunakan timeout untuk operasi yang berpotensi tidak selesai.

## 5. Project Configuration Security

Konfigurasi proyek dapat menentukan executable, arguments, working directory, environment variables, dependencies, dan tunnel settings.

Karena itu, project configuration harus dianggap sebagai **untrusted input** sampai diverifikasi.

### 5.1 Configuration Validation

Semua konfigurasi harus:

- Memiliki schema dan version yang jelas.
- Divalidasi sebelum disimpan.
- Divalidasi kembali sebelum digunakan.
- Menolak field yang tidak dikenal jika field tersebut dapat mengubah perilaku keamanan.
- Menolak tipe data yang tidak sesuai.
- Menangani konfigurasi malformed dengan aman.

Jangan mengeksekusi konfigurasi yang gagal melewati validasi.

### 5.2 Importing Projects

Saat pengguna mengimpor konfigurasi proyek:

- Jangan otomatis menjalankan services.
- Tampilkan daftar services yang ditemukan.
- Tampilkan executable dan arguments yang akan digunakan.
- Tampilkan shell execution jika dikonfigurasi.
- Tampilkan network exposure dan tunnel configuration.
- Tampilkan permission requirements.
- Berikan kesempatan untuk meninjau konfigurasi sebelum menjalankannya.

Importing a project must never imply permission to execute it.

### 5.3 Path Traversal Protection

Semua filesystem path harus divalidasi.

Contoh path berbahaya:

```text
../../../../home/user/.ssh
../../AppData/Roaming
/etc/shadow
```

Rules:

- Validasi canonical path sebelum melakukan operasi filesystem.
- Terapkan project root boundary untuk operasi yang seharusnya terbatas pada proyek.
- Jangan hanya mengandalkan string prefix untuk memeriksa path.
- Perhatikan symbolic links dan junctions.
- Cegah path traversal melalui konfigurasi maupun user input.
- Tolak operasi yang keluar dari permitted directory kecuali pengguna memberikan izin eksplisit.

Periksa kembali path saat operasi dilakukan untuk mengurangi risiko symlink atau filesystem race condition.

### 5.4 Configuration Execution Policy

Konfigurasi proyek tidak boleh memiliki kemampuan untuk:

- Mengunduh dan menjalankan script secara otomatis.
- Mengubah permission sistem.
- Menonaktifkan security tools.
- Mengubah firewall.
- Mengubah konfigurasi SSH pengguna.
- Mengubah system environment variables tanpa izin.
- Menghapus file di luar project directory.
- Menjalankan perintah administratif secara tersembunyi.

## 6. Secrets and Credential Management

Secrets mencakup:

- API keys.
- Database credentials.
- SSH private keys.
- Access tokens.
- Webhook secrets.
- Passwords.
- Session credentials.
- Private service configuration.

### 6.1 Secret Storage

Gunakan native secure credential storage:

- Windows: Windows Credential Manager.
- macOS: Keychain.
- Linux: Secret Service atau provider secure storage yang sesuai.

Rules:

- Jangan menyimpan secret sebagai plaintext di SQLite.
- Jangan menyimpan secret di YAML project configuration.
- Jangan menyimpan secret di frontend state secara persisten.
- Jangan menyimpan secret di application logs.
- Jangan menyimpan secret di crash reports.
- Jangan menyimpan secret di Git repository.

Jika secure credential storage tidak tersedia, jangan diam-diam melakukan fallback ke plaintext storage.

### 6.2 Secret References

Project configuration hanya boleh menyimpan referensi terhadap secret.

Contoh:

```yaml
environment:
  DATABASE_URL:
    secret_ref: "database-url"
  API_KEY:
    secret_ref: "topup-api-key"
```

Secret value harus diambil melalui secure credential provider saat dibutuhkan.

### 6.3 Environment Variables

Environment variables dapat berisi informasi sensitif.

Rules:

- Jangan menampilkan seluruh environment variables secara otomatis.
- Redact sensitive values sebelum logging.
- Jangan menyimpan environment snapshot secara default.
- Jangan mengirim environment variables ke diagnostics engine eksternal.
- Jangan menampilkan secret dalam error message.
- Hindari meneruskan environment variables sistem yang tidak diperlukan ke child process.

### 6.4 Secret Redaction

Redaction harus dilakukan sebelum data mencapai persistent logging layer.

Minimal redaction targets:

- PASSWORD
- TOKEN
- SECRET
- API_KEY
- ACCESS_KEY
- PRIVATE_KEY
- DATABASE_URL
- AUTHORIZATION
- COOKIE

Redaction tidak boleh bergantung sepenuhnya pada nama variable. Format secret yang dikenali juga harus dipertimbangkan.

## 7. SSH and Network Security

SSH tunnel management memiliki risiko karena DevDeck dapat membuka koneksi ke sistem eksternal.

### 7.1 SSH Security

- Gunakan SSH client atau library yang terpercaya.
- Jangan menonaktifkan host key verification.
- Jangan menggunakan insecure host key policy secara default.
- Jangan menampilkan private key dalam log.
- Jangan menyimpan SSH password sebagai plaintext.
- Gunakan OS credential storage untuk credential references.
- Jangan memodifikasi `~/.ssh/config` tanpa persetujuan.
- Jangan mengubah file `known_hosts` secara otomatis tanpa kebijakan yang jelas.

Jika host key berubah, tampilkan warning dan minta pengguna melakukan verifikasi.

### 7.2 Tunnel Binding

Port forwarding harus memiliki konfigurasi binding yang jelas.

Default:

- Bind local tunnel ke `127.0.0.1`.
- Jangan menggunakan `0.0.0.0` secara otomatis.
- Jangan mengekspos local service ke jaringan publik tanpa persetujuan.
- Tampilkan local address dan port yang digunakan.
- Deteksi port conflict sebelum startup.
- Validasi target host dan port.

### 7.3 Network Access

DevDeck tidak boleh membuka network control server secara default.

Jika fitur network listener dibutuhkan di masa depan:

- Harus dinonaktifkan secara default.
- Harus memiliki authentication.
- Harus menggunakan secure transport jika melewati jaringan tidak tepercaya.
- Harus membatasi operasi berdasarkan authorization.
- Tidak boleh menyediakan arbitrary command execution endpoint tanpa kontrol ketat.

### 7.4 External Services

Integrasi ngrok, Cloudflare Tunnel, Midtrans, Digiflazz, dan layanan eksternal lainnya harus mengikuti prinsip:

- Tidak menyimpan token dalam konfigurasi plaintext.
- Tidak mengirim credential ke endpoint yang tidak diverifikasi.
- Tidak mengubah konfigurasi tunnel tanpa persetujuan.
- Tidak menganggap koneksi eksternal selalu aman.
- Menampilkan informasi exposure kepada pengguna.

## 8. Frontend, IPC, and Tauri Security

Frontend tidak boleh menjadi trusted security boundary.

Semua operasi sensitif harus diverifikasi oleh Rust backend.

### 8.1 IPC Commands

Setiap IPC command harus:

- Memvalidasi seluruh input.
- Memeriksa authorization.
- Membatasi scope operasi.
- Mengembalikan typed error.
- Menghindari detail internal sensitif.
- Tidak menerima arbitrary filesystem path tanpa validasi.

Jangan menyediakan generic IPC command seperti:

```text
execute_any_command(command)
read_any_file(path)
delete_any_file(path)
```

Gunakan command dengan tujuan dan batasan yang jelas.

### 8.2 Tauri Capabilities

- Gunakan minimum required permissions.
- Batasi plugin permissions.
- Jangan memberikan unrestricted filesystem access.
- Jangan memberikan unrestricted shell access.
- Jangan memberikan unrestricted process access.
- Jangan menambahkan capability hanya untuk mempermudah frontend implementation.

Setiap capability tambahan harus memiliki alasan teknis yang terdokumentasi.

### 8.3 Frontend Security

- Hindari unsafe HTML rendering.
- Jangan menggunakan `dangerouslySetInnerHTML` untuk untrusted content.
- Jangan mempercayai output process sebagai HTML.
- Jangan mengeksekusi script dari log output.
- Jangan memasukkan external content ke DOM tanpa sanitization.
- Gunakan Content Security Policy yang ketat dan sesuai kebutuhan Tauri.
- Jangan memuat remote JavaScript secara otomatis.

### 8.4 Event Security

Backend events harus memiliki typed payload.

- Jangan mengirim secret melalui events.
- Jangan mengirim data internal yang tidak diperlukan frontend.
- Validasi payload sebelum diproses.
- Pastikan event listener dibersihkan saat component unmount.
- Jangan menganggap event dari frontend sebagai bukti authorization.

## 9. Logging and Diagnostics Security

Logs dapat mengandung informasi sensitif dan output yang tidak dapat dipercaya.

### 9.1 Log Handling

- Redact secrets sebelum persistence.
- Batasi ukuran log.
- Gunakan log rotation.
- Terapkan retention policy.
- Hindari menyimpan data yang tidak diperlukan.
- Pisahkan stdout dan stderr.
- Jangan menyimpan private key atau credentials.
- Jangan menampilkan full environment variables.

### 9.2 Untrusted Log Output

Process output harus dianggap sebagai untrusted data.

- Jangan mengeksekusi ANSI control sequences yang berbahaya.
- Sanitasi terminal escape sequences.
- Jangan menginterpretasikan log sebagai HTML.
- Batasi panjang satu log entry.
- Tangani binary atau malformed output dengan aman.
- Hindari rendering yang memungkinkan UI injection.

### 9.3 Diagnostics Engine

Diagnostics harus bersifat read-only.

Diagnostics engine tidak boleh:

- Menjalankan command untuk memperbaiki masalah secara otomatis.
- Mengubah konfigurasi service.
- Menghapus file.
- Mengubah permission.
- Mengirim log ke layanan eksternal tanpa persetujuan.
- Mengklaim dugaan sebagai confirmed root cause.

Setiap hasil diagnosis harus membedakan:

1. Confirmed fact.
2. Observed symptom.
3. Possible cause.
4. Suggested action.

Jika AI diagnostics ditambahkan di masa depan, pengiriman data harus memerlukan persetujuan eksplisit dan menyediakan informasi tentang data yang akan dikirim.

## 10. Database and Local Data Security

SQLite digunakan untuk metadata aplikasi dan execution history.

Rules:

- Gunakan parameterized queries.
- Jangan membangun SQL menggunakan string concatenation dari user input.
- Gunakan transactions untuk operasi yang memerlukan atomicity.
- Validasi data sebelum persistence.
- Jangan menyimpan secrets di database biasa.
- Batasi data yang disimpan sesuai kebutuhan.
- Terapkan database migration secara versioned.
- Jangan menghapus database otomatis ketika migration gagal.

Data corruption atau migration failure tidak boleh menyebabkan silent data loss.

## 11. Dependency and Supply Chain Security

Setiap dependency baru meningkatkan attack surface.

Sebelum menambahkan dependency, agent harus mengevaluasi:

- Maintenance status.
- Project reputation.
- Known vulnerabilities.
- License compatibility.
- Platform support.
- Required permissions.
- Transitive dependencies.
- Binary size and runtime overhead.

Rules:

- Jangan menambahkan dependency hanya untuk menghindari implementasi sederhana.
- Jangan menggunakan dependency yang tidak jelas sumbernya.
- Jangan menjalankan install script yang tidak dipahami.
- Jangan mengunduh binary dari sumber tidak terpercaya.
- Jangan menonaktifkan dependency security checks.
- Pin dependency versions jika sesuai dengan package ecosystem.
- Gunakan lockfiles dan commit perubahan lockfile yang diperlukan.

Dependency update harus dievaluasi dan diuji sebelum digunakan dalam release.

## 12. Application Update and Distribution Security

Jika auto-update ditambahkan di masa depan:

- Update package harus memiliki signature verification.
- Update source harus diverifikasi.
- Jangan menjalankan binary yang signature-nya tidak valid.
- Jangan melewati integrity checks.
- Jangan melakukan silent downgrade.
- Sediakan mekanisme rollback yang aman.
- Jangan mengunduh dan menjalankan executable dari arbitrary URL.

Release artifact harus dihasilkan melalui proses build yang dapat diaudit.

## 13. Cross-Platform Security

Implementasi keamanan harus mempertimbangkan perbedaan sistem operasi.

### Windows

- Hindari menjalankan aplikasi dengan Administrator secara default.
- Gunakan Windows Job Objects untuk process tree management jika sesuai.
- Hindari command injection melalui PowerShell atau CMD.
- Tangani Windows path, junctions, dan reparse points.
- Gunakan Windows Credential Manager untuk secrets.

### Linux

- Jangan menjalankan DevDeck sebagai root secara default.
- Gunakan process groups atau mekanisme OS yang sesuai.
- Perhatikan symbolic links dan file permissions.
- Gunakan Secret Service jika tersedia.
- Jangan mengasumsikan semua distro memiliki credential provider yang sama.

### macOS

- Jangan meminta elevated privileges tanpa alasan.
- Perhatikan App Sandbox dan permission model jika digunakan.
- Gunakan Keychain untuk credential storage.
- Tangani process groups dan application lifecycle sesuai platform.

Platform-specific security implementation harus diisolasi pada infrastructure layer, bukan disebarkan ke business logic.

## 14. Error Handling and Failure Safety

Error handling tidak boleh menciptakan kondisi yang lebih tidak aman.

Rules:

- Jangan mengabaikan security-related errors.
- Jangan melanjutkan operasi setelah authorization failure.
- Jangan melakukan insecure fallback ketika credential provider gagal.
- Jangan menonaktifkan TLS verification saat koneksi gagal.
- Jangan mengabaikan host key mismatch.
- Jangan melanjutkan process startup jika konfigurasi gagal divalidasi.
- Jangan menghapus data sebagai recovery otomatis.

Jika kondisi keamanan tidak dapat diverifikasi, operasi harus gagal secara aman.

## 15. Privacy and Data Collection

DevDeck pada dasarnya merupakan local-first application.

Default behavior:

- Tidak mengirim telemetry.
- Tidak mengunggah logs.
- Tidak melakukan cloud synchronization.
- Tidak mengirim project configuration ke server eksternal.
- Tidak mengumpulkan source code.
- Tidak mengirim environment variables.
- Tidak melakukan background analytics.

Jika fitur eksternal ditambahkan, pengguna harus mengetahui:

- Data apa yang dikirim.
- Tujuan pengiriman.
- Layanan penerima.
- Kapan data dikirim.
- Cara menonaktifkan fitur tersebut.

## 16. Security Requirements for AI Agents

Semua coding agents yang bekerja pada repository DevDeck wajib mengikuti aturan ini.

Agent dilarang:

- Menyimpan credentials atau secrets di source code.
- Menggunakan hardcoded API keys.
- Menonaktifkan TLS atau SSH host verification.
- Menambahkan unrestricted shell execution.
- Memberikan frontend akses langsung ke arbitrary filesystem operations.
- Menghapus security validation untuk membuat fitur bekerja.
- Mengubah permission sistem tanpa persetujuan.
- Menambahkan telemetry tanpa persetujuan.
- Mengunduh dan menjalankan script eksternal secara otomatis.
- Mengganti secure storage dengan plaintext storage.
- Menggunakan `unwrap()` atau `expect()` pada production security-sensitive paths.
- Menyembunyikan security errors.
- Menganggap konfigurasi proyek sebagai trusted input.
- Mengimplementasikan automatic destructive recovery.
- Mengubah security architecture tanpa persetujuan.

Agent wajib:

- Memvalidasi input pada backend.
- Menambahkan test untuk security-sensitive code.
- Memeriksa dependency baru.
- Menjaga secrets tetap berada di secure storage.
- Memastikan error handling fail-safe.
- Mendokumentasikan security implications dari fitur baru.
- Melaporkan security limitations yang belum diselesaikan.

Jika sebuah task bertentangan dengan security policy, agent harus menghentikan implementasi bagian yang bermasalah dan menjelaskan konflik tersebut.

## 17. Security Testing

Security testing wajib menjadi bagian dari pengembangan.

Minimal test coverage:

### Input Validation

- Malformed YAML.
- Unknown configuration fields.
- Invalid service definitions.
- Invalid executable path.
- Invalid port values.
- Invalid environment variable references.

### Filesystem

- Path traversal.
- Symlink escape.
- Invalid project root.
- Unauthorized directory access.
- File replacement and race conditions.

### Process Management

- Duplicate process prevention.
- Process crash handling.
- Process tree cleanup.
- Startup timeout.
- Shutdown timeout.
- Malicious command arguments.
- Excessive stdout/stderr output.

### Secrets

- Secret redaction.
- Secret persistence verification.
- Credential provider failure.
- Secret reference resolution.
- No secret leakage through error messages.

### IPC and Frontend

- Invalid IPC payload.
- Unauthorized operations.
- Malformed event payload.
- Untrusted log rendering.
- Unsafe HTML injection attempts.

### Network and SSH

- Invalid host configuration.
- Host key mismatch.
- Invalid forwarding configuration.
- Local binding restrictions.
- Credential handling.

Security tests harus memverifikasi perilaku sistem, bukan hanya keberhasilan fungsi dalam kondisi normal.

## 18. Security Review Checklist

Sebelum fitur dianggap selesai, lakukan pemeriksaan berikut:

- [ ] Seluruh input divalidasi di backend.
- [ ] Tidak ada secret plaintext.
- [ ] Tidak ada arbitrary command execution tanpa explicit configuration.
- [ ] Tidak ada unrestricted filesystem access.
- [ ] Tidak ada silent privilege escalation.
- [ ] Tidak ada insecure network defaults.
- [ ] Tidak ada disabled TLS atau SSH verification.
- [ ] Process lifecycle memiliki cleanup yang benar.
- [ ] Logs tidak membocorkan credentials.
- [ ] Untrusted output tidak dieksekusi atau dirender sebagai HTML.
- [ ] Error handling menggunakan fail-safe behavior.
- [ ] Security-sensitive operations memiliki test.
- [ ] Dependency baru telah dievaluasi.
- [ ] Dokumentasi security diperbarui jika diperlukan.

## 19. Security Incident Handling

Jika ditemukan security vulnerability:

1. Hentikan perubahan yang berpotensi memperburuk masalah.
2. Identifikasi komponen dan versi yang terdampak.
3. Tentukan dampak terhadap data, credentials, filesystem, dan process execution.
4. Jangan menghapus bukti atau logs yang diperlukan untuk investigasi.
5. Buat perbaikan yang membatasi dampak vulnerability.
6. Tambahkan regression tests.
7. Dokumentasikan root cause dan remediation.
8. Verifikasi bahwa perbaikan tidak membuka vulnerability baru.

Jangan mengklaim vulnerability telah diperbaiki sebelum validasi dilakukan.

## 20. Final Security Rule

Security requirements dalam dokumen ini bersifat mandatory.

Ketika terdapat konflik antara kemudahan implementasi dan keamanan, agent harus memilih pendekatan yang lebih aman.

Jika pendekatan aman tidak memungkinkan fitur bekerja sesuai kebutuhan, agent wajib menjelaskan trade-off dan meminta keputusan pengguna.

**DevDeck harus membantu pengguna mengelola development environment, bukan menjadi sumber risiko baru bagi sistem yang dikelolanya.**
