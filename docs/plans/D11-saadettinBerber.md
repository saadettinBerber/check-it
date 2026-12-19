# `D11-saadettinBerber` — CLI (`--format`, `--max-body`) ve Java uçtan uca testleri

**Kabul koşulu** `executor.rs` Java yerleşik araçlarını ve `run_format_pass` fonksiyonunu bağlar; `check-it-cli` `--format` (önce biçimlendir → `DiffScope` yeniden hesapla → denetle) ve `--max-body <N>` (`0` → `2`) bayraklarını ekler; `tests/java_integration.rs` geçici Java/Maven repoları ve stub araçlarla uçtan uca `0`/`1`/`2`, gölgeleme, `--class`, `--strict` ve `git status` temizliğini doğrular.

**Ön koşul** `D9-saadettinBerber` ve `D10-saadettinBerber` `main` dalına birleştirildi.

**Dal / worktree** `feat/phase2-cli` (sahiplik: `crates/check-it-adapters/src/{executor,lib}.rs` ve `crates/check-it-cli/**`)

**Kapsanan refactor** [`R4`](sub-agent/R4.md)

## Test sınırı

- `crates/check-it-cli/src/cli.rs` birim testleri (`--format`, `--max-body 0` reddi).
- `crates/check-it-cli/tests/java_integration.rs` (`CARGO_BIN_EXE_check-it`, geçici Java/Maven git repoları, stub `java`/`mvn`/`law-of-demeter`).

## Kısa yolculuklar

### Y1 · Adaptör yönlendirme ve `run_format_pass`
- **Testler:** `executes_java_builtin_steps_through_executor`, `runs_format_pass_only_for_format_steps`
- **Red:** `executor.rs` `google-java-format`, `checkstyle` ve `law-of-demeter` araçlarını `unsupported builtin tool` olarak reddediyor ve `run_format_pass` yok.
- **Green:** Üç Java yerleşik aracı `execute_step`'e bağlanır; `run_format_pass` biçimlendirme adımlarını (`rustfmt` / `google-java-format`) `FormatMode::Apply` ile çalıştırır.

### Y2 · CLI `--format` ve `--max-body` bayrakları
- **Testler:** `parses_format_and_max_body_flags`, `rejects_zero_max_body_with_exit_code_two`, `format_flag_recomputes_diff_scope_before_checking`
- **Red:** `SharedFlags` içinde `--format` ve `--max-body` yok; `pipeline.rs` biçimlendirme sonrası `DiffScope`'u yeniden hesaplamıyor.
- **Green:** `--format` ve `--max-body <N>` (`NonZeroUsize`, `0` → çıkış `2`) eklenir; `--format` aktifken önce `run_format_pass` koşulur, hata varsa `stderr` + `2`, yoksa `DiffScope` yeniden hesaplanıp denetim akışı çalıştırılır; `AdapterContext` `data_dir`, `diff_scope`, `scope_mode`, `format_mode`, `max_body` ile doldurulur.

### Y3 · Java uçtan uca entegrasyon testleri
- **Testler:** `runs_java_check_flow_with_shadowing_and_lod_findings`, `passes_max_body_and_class_flags_to_java_checks`, `missing_java_jar_writes_stderr_and_exits_two`, `java_check_without_format_leaves_git_status_clean`
- **Red:** `check-it` ikilisinin gerçek Java/Maven proje belirteciyle `java-check` akışını uçtan uca yürüttüğü test yok.
- **Green:** `tests/java_integration.rs` geçici Java/Maven reposu + stub araçlarla `0`/`1`/`2`, `methodLengthError` → `methodLengthWarning` gölgelemesi, `--strict`, `--class` ve `git status` temizliğini doğrular.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
