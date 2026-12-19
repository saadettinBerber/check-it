# `D14-saadettinBerber` — `doctor` ve SHA-256 doğrulamalı otomatik JAR kurulumu

**Kabul koşulu** `check-it-adapters/src/doctor.rs` platform dizinlerini, yapılandırma katmanlarını, etkin veya tüm yerleşik araç yürütülebilirlerini ve `tool_catalog.rs` içindeki 5 yönetilen JAR dosyasını saf Rust SHA-256 ile denetler; `--install` kipinde eksik veya bozuk JAR dosyalarını `CommandRunner` üzerinden `curl -fsSL -o <temp.part> <url>` ile indirir, akışlı SHA-256 doğrular (uyuşmazlıkta `.part` RAII ile silinir) ve atomik `fs::rename` ile `data_dir` içine kurar.

**Ön koşul** `D12-saadettinBerber` `main` dalına birleştirildi.

**Dal / worktree** `feat/doctor-installer` (sahiplik: `crates/check-it-adapters/src/doctor.rs` ve `crates/check-it-adapters/tests/doctor.rs`)

**Kapsanan refactor** [`R5`](sub-agent/R5.md)

## Test sınırı

- `crates/check-it-adapters/tests/doctor.rs` (geçici dizinler ve sahte `CommandRunner`; canlı ağ bağlantısı yok)

## Kısa yolculuklar

### Y1 · Yönetilen JAR durum ve SHA-256 doğrulaması
- **Testler:** `verifies_managed_jar_in_env_data_dir_legacy_dir_missing_and_mismatch`
- **Red:** `verify_managed_jar` yok.
- **Green:** Önce `step_env` (açık env override varsa), sonra `data_dir`, ardından enjekte edilen `legacy_dir` (`~/.local/share/java-check`) kontrol edilir; dosya varsa `sha256.rs` ile akışlı özet hesaplanır ve sonuç `JarHealth::{EnvOverrideValid, EnvOverrideInvalid, PresentData, PresentLegacy, Missing, ChecksumMismatch}` olarak sınıflanır. Testler `HOME` değişkenini değiştirmeden enjekte `legacy_dir` ve `step_env` ile çalışır.

### Y2 · SHA-256 doğrulamalı ve atomik otomatik JAR kurulumu
- **Testler:** `skips_download_when_managed_jar_already_valid`, `downloads_verifies_and_atomically_renames_missing_or_corrupt_jar`, `removes_part_file_and_errors_on_checksum_mismatch_or_curl_failure`, `rejects_corrupt_env_override_without_silent_data_dir_install`
- **Red:** `install_managed_jar` yok.
- **Green:** Geçerli `EnvOverrideValid`, `PresentData` veya `PresentLegacy` varsa indirme atlanır. `EnvOverrideInvalid` durumunda (kullanıcı açık env override'ı bozuk dosyayı gösteriyorsa) `data_dir` içine sessizce indirip sağlıklı saymak yerine doğrudan hata döner. Eksik veya bozuk `data_dir` dosyasında aynı dosya sistemindeki `<data_dir>/<jar>.<pid>.<seq>.part` hedefine `CommandSpec::new("curl").args(["-fsSL", "--proto", "=https", "--tlsv1.2", "-o", part, url])` çalıştırılır; SHA-256 tutmazsa RAII koruyucu `.part` dosyasını silip hata döner; tutarsa atomik `fs::rename` ile hedefe taşınır ve eski bozuk dosya üzerine yazılır.

### Y3 · `run_doctor` raporu ve sağlık kararı
- **Testler:** `doctor_reports_healthy_only_when_required_tools_and_jars_pass`, `doctor_install_mode_repairs_missing_jars_and_all_mode_checks_every_jar`
- **Red:** `run_doctor` ve `DoctorReport` yok.
- **Green:** `DoctorRequest` (`data_dir`, `legacy_dir: Option<PathBuf>`, `step_env: BTreeMap<String, String>`, `required_tools`, `managed_jars`, `install`, `check_all`) üzerinden araç ve JAR raporları tek tipli `DoctorReport` olarak döner; `install = true` iken eksik/bozuk `data_dir` JAR'ları otomatik kurulur ve yeniden doğrulanır; `curl` yalnız indirme gerektiğinde aranır (tüm gerekli JAR'lar geçerliyken ve `--install` yokken eksik `curl` `doctor`'ı düşürmez). `is_healthy()` yalnız tüm gerekli araçlar ve JAR'lar sorunsuz olduğunda `true` döner.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check`, `cargo tree -p check-it-core --edges normal` ve 4 zorunlu kontrol yeşil.
