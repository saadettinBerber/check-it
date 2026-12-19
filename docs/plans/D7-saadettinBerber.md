# `D7-saadettinBerber` — `check-it-cli`: CLI ve uçtan uca doğrulama

**Kabul koşulu** `[[bin]] name = "check-it"` (`clap`: `check` `--class`/`--since`/`--strict`, `run <akış>`), doğru yürütme sırası, `stdout`/`stderr` kesin ayrımı, tüm ortam/yapılandırma/I/O hatalarının `stderr` + `ExitCode::from(2)` dönmesi, uyarı günlüğü yazma/her çalışmada 7 gün budama (`CARGO_TARGET_DIR`/`target_directory` → `<git-dir>` → temp), `--strict` altında günlük yazılmaması ve `tests/` altında uçtan uca stub araç/worktree entegrasyon testleri doğrulanır.

**Ön koşul** `D6-saadettinBerber` `main` dalına birleştirildi.

**Dal / worktree** `feat/cli-orchestration` (sahiplik: yalnız `crates/check-it-cli/**`)

**Kapsanan refactor** [`R3`](sub-agent/R3.md)

## Test sınırı

- Argüman ayrıştırma ve rapor biçimlendirme: `crates/check-it-cli/src/**/tests`.
- Uçtan uca CLI davranışı: `crates/check-it-cli/tests/cli_integration.rs` (`env!("CARGO_BIN_EXE_check-it")`, geçici git reposu, `git worktree add`, izole `HOME`/`XDG_CONFIG_HOME`/global config, platforma uygun stub araçlar).

## Kısa yolculuklar

### Y1 · CLI komutları ve doğru birleştirme sırası
- **Testler:** `runs_check_flow_with_class_since_and_strict_flags`, `runs_named_custom_flow_without_requiring_git_when_not_diff_scoped`, `reports_missing_required_tool_with_step_and_layer_on_stderr_exit_two`
- **Red:** `clap` komut yapısı ve composition root yok.
- **Green:** Sıra sabitlenir: config → `ExecutionPlan` → önkoşul kontrolü (eksikte adım+katman bağlamlı `stderr` + `2`) → diff-kapsamlıysa git → adaptörler → rapor.

### Y2 · `stdout` raporu, uyarı günlüğü ve `--strict` kuralı
- **Testler:** `prints_summary_and_grouped_errors_to_stdout_and_writes_warning_log`, `prunes_warning_logs_older_than_seven_days_on_every_run`, `strict_mode_prints_warnings_to_stdout_exits_one_and_writes_no_log`, `respects_cargo_target_dir_and_falls_back_to_git_dir_for_logs`
- **Red:** Terminal rapor biçimlendirici, günlük yazıcı ve 7 gün budama bağlantısı yok.
- **Green:** Yalnız `stdout`'a özet, dosya başına gruplanmış hatalar ve `--strict` uyarıları yazılır; `--strict` yoksa uyarılar `<log_dir>/YYYY-MM-DD_HH-MM-SS-<pid>-<seq>.log` dosyasına kaydedilir; her çalışmada 7 günden eski `.log` dosyaları silinir.

### Y3 · Hata akışı (`stderr` + `2`) ve hedefi kirletmeme
- **Testler:** `config_conflict_and_invalid_since_write_only_to_stderr_and_exit_two`, `four_layer_worktree_override_leaves_git_status_clean`, `warning_log_write_failure_writes_to_stderr_and_exits_two`
- **Red:** Tüm hata sınıflarının `stdout` sızıntısı olmadan `stderr` + `2` döndürdüğü ve `git status` temizliği doğrulanmadı.
- **Green:** `main() -> ExitCode` sınırında tüm yapılandırma, önkoşul, Git, araç ve günlük I/O hataları `stderr`'e yazılıp `ExitCode::from(2)` döner; `Cargo.toml` ve kaynak dosyalar değiştirilmez.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
