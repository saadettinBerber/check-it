# `D15-saadettinBerber` — CLI (`final`, `doctor`) ve uçtan uca testler

**Kabul koşulu** `check-it` ikilisi `final [base-branch]` ve `doctor [--install] [--all]` alt komutlarını sunar; `final` akışı `merge-base` çözümlemesini `since` ve `AdapterContext::diff_base` alanlarına aktarır (`ScopeMode::WholeFile`, 0 değişiklik → `no changed files` + `0`), `doctor` dizinleri/katmanları/araçları/JAR durumlarını raporlayıp `--install` ile otomatik kurulumu tetikler ve `tests/{final_integration,doctor_integration}.rs` geçici git repoları + stub araçlarla `0`/`1`/`2` sözleşmesini doğrular.

**Ön koşul** `D13-saadettinBerber` ve `D14-saadettinBerber` `main` dalına birleştirildi.

**Dal / worktree** `feat/phase3-cli` (sahiplik: `crates/check-it-cli/**`)

**Kapsanan refactor** [`R5`](sub-agent/R5.md)

## Test sınırı

- `crates/check-it-cli/src/cli.rs` birim testleri
- `crates/check-it-cli/tests/final_integration.rs` (`CARGO_BIN_EXE_check-it`, geçici git dalları, stub `cargo`/`mvn`/`javac`)
- `crates/check-it-cli/tests/doctor_integration.rs` (`CARGO_BIN_EXE_check-it`, stub `curl` ve sahte araç dizinleri)

## Kısa yolculuklar

### Y1 · CLI alt komutları (`final` ve `doctor`)
- **Testler:** `parses_final_with_optional_base_branch`, `parses_doctor_with_install_and_all_flags`
- **Red:** `RawCommand` içinde `Final` ve `Doctor` yok; `CliRequest::since` varsayılan `"HEAD"` ile açık `--since` değerini ayıramıyor.
- **Green:** `CliRequest::since: Option<String>` yapılır (`check`/`run` için varsayılan `"HEAD"`). `Final(FinalArgs)` (`base_branch: Option<String>`) ve `Doctor(DoctorArgs)` (`--install`, `--all`) eklenir; mevcut `--since`, `--strict`, `--config-dir` ve `--cwd` bayrakları korunur.

### Y2 · Pipeline `final` ve `doctor_cmd.rs`
- **Testler:** `final_runs_rust_final_and_logs_surviving_mutants_as_warnings`, `final_runs_java_final_pit_before_error_prone`, `final_with_no_changes_or_invalid_base_branch_respects_exit_contract`
- **Red:** `pipeline.rs` `final` taban dal çözümlemesi yapmıyor ve `doctor_cmd.rs` yok.
- **Green:** `final` için `base_branch` verilmişse `resolve_base_branch(Some(base))`; verilmemişse `request.since` `Some(rev)` ise o revizyon, `None` ise `GitInspector::resolve_base_branch(None)` (`origin/HEAD` → `main` → `master`) kullanılır; çözülen SHA hem `diff_scope` hem `AdapterContext::diff_base` içine verilir ve akış her zaman `ScopeMode::WholeFile` ile koşar. `doctor_cmd.rs`, katman dosya yollarını `check_it_config::resolve_layer_file` ile bulur; varsayılan kapsam etkin `check` + `final` akışlarıdır (Java olmayan depolarda Java JAR'ları isteğe bağlıdır), `--all` tüm yerleşik araçları ve 5 JAR'ı denetler. Sağlıklı durumda `stdout` durum raporu + çıkış `0`; eksik araç/JAR, checksum uyuşmazlığı veya indirme hatasında `stdout` durum raporu + `stderr` kısa hata özeti + çıkış `2`; yapılandırma ayrıştırma hatasında yalnız `stderr` + çıkış `2`.

### Y3 · `doctor` uçtan uca entegrasyon testleri
- **Testler:** `doctor_reports_missing_tools_and_jars_with_exit_two`, `doctor_install_downloads_verifies_sha256_and_exits_zero`, `doctor_install_rejects_bad_checksum_and_cleans_part_file`
- **Red:** `check-it doctor [--install] [--all]` uçtan uca testleri yok.
- **Green:** `tests/doctor_integration.rs` geçici `CHECK_IT_DATA_DIR`, `PATH` stub'ları ve gerçek SHA-256 doğrulayan stub `curl` ile sağlıklı `0`, eksik `2`, otomatik kurulum `0` ve bozuk özet `2` + `.part` temizliğini doğrular.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check`, `cargo tree -p check-it-core --edges normal` ve 4 zorunlu kontrol yeşil.
