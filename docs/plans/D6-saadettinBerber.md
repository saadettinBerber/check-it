# `D6-saadettinBerber` — `check-it-adapters`: Rust ve `custom` adaptörleri

**Kabul koşulu** `rustfmt` diff ayrıştırma/indirgeme, `clippy` JSON + dize/yorum farkındalı `item_end` + gömülü varsayılanlarla idempotent/benzersiz geçici atomik `clippy.toml` (`Command::env("CLIPPY_CONF_DIR", ...)`), `custom` (`argv`/`shell`) çıkış kodu/sinyal eşlemesi ve `std::thread::scope` plan-sıralı paralellik + panik yakalama sahte thread-safe `CommandRunner` ve fixture'larla doğrulanır.

**Ön koşul** [`R2`](sub-agent/R2.md) tamamlandı.

**Dal / worktree** `feat/rust-and-command-adapters` (sahiplik: yalnız `crates/check-it-adapters/**`)

**Kapsanan refactor** [`R3`](sub-agent/R3.md)

## Test sınırı

Gerçek `cargo fmt`/`clippy` kurulumu gerekmez. Tüm adaptör testleri thread-safe (`Send + Sync`) sahte `CommandRunner` ve `crates/check-it-adapters/tests/fixtures/` sabit çıktılarıyla çalışır.

## Kısa yolculuklar

### Y1 · `rustfmt` adaptörü ve çıkış kodu sözleşmesi
- **Testler:** `parses_rustfmt_diff_lines_and_collapses_per_file`, `returns_environment_error_when_rustfmt_fails_without_diff`
- **Red:** `rustfmt` çıktı ayrıştırıcısı ve hata/bulgu ayrımı yok.
- **Green:** `rustfmt` diff çıktısından satır bazlı bulgu üretir (çekirdek dosya başına indirger); `exit code == 0` temiz, `1` + geçerli diff → `Findings`, `>= 2` veya geçersiz non-zero veya `TerminatedBySignal` → `EnvironmentError`.

### Y2 · `clippy` JSON adaptörü ve dize/yorum farkındalı `item_end`
- **Testler:** `grades_too_many_lines_warn_up_to_twenty_and_error_above`, `skips_test_only_lints_for_test_and_bench_targets`, `item_end_ignores_braces_inside_strings_and_comments`, `compiler_error_code_returns_environment_error`
- **Red:** Clippy JSON ayrıştırma, test/bench muafiyeti ve güvenli `item_end` tarayıcısı yok.
- **Green:** `cargo clippy --workspace --all-targets --message-format=json` ayrıştırılır; `too_many_lines` `5..=20` WARN / `>20` ERROR; derleme hatası (E-kodu/kodsuz error) → `EnvironmentError`; `item_end` dize, char sabiti ve `//`/`/* */` yorumlarındaki `{`/`}` karakterlerini yok sayar.

### Y3 · Idempotent, atomik `clippy.toml` birleştirme
- **Testler:** `merges_embedded_defaults_with_project_clippy_toml_using_toml_parser`, `does_not_rewrite_clippy_toml_when_content_is_unchanged`, `writes_via_unique_temp_file_and_falls_back_when_target_missing`
- **Red:** Gömülü `clippy.toml` varsayılanları (`my-setup` `origin/main:rust/clippy.toml`: `too-many-lines-threshold = 4`, `too-many-arguments-threshold = 3`, `max-fn-params-bools = 0`, `allow-*-in-tests = true`) ve TOML tabanlı atomik yazıcı yok.
- **Green:** `toml` ayrıştırıcısıyla araç anahtarları kazanacak şekilde birleştirilir; hedef dizin sırası `<target_directory>/check-it/` → `<git-dir>/check-it/` → `temp_dir()/check-it/`. İçerik birebir aynıysa yeniden yazılmaz; değişiklikte aynı dizinde `clippy.toml.<pid>.<seq>.tmp` oluşturulup atomik `rename` yapılır; `CLIPPY_CONF_DIR` yalnız `Command::env` ile aktarılır.

### Y4 · `custom` adaptörü ve `std::thread::scope` plan-sıralı paralellik
- **Testler:** `custom_step_maps_exit_zero_to_clean_one_to_finding_and_two_plus_to_env_error`, `parallel_execution_returns_outcomes_in_plan_order_regardless_of_completion`, `worker_panic_is_converted_to_environment_error`
- **Red:** `custom` (`argv`/`shell`) çıkış kodu eşlemesi ve paralel yürütücü yok.
- **Green:** `custom` adımında `0` → temiz, `1` → tek hata bulgusu (kısa çıktı mesajıyla), `>= 2` veya `SpawnNotFound` veya `TerminatedBySignal` → `EnvironmentError`. `std::thread::scope` sonuçları plan sırasıyla toplar; her işçi `std::panic::catch_unwind` ile korunur ve panik `EnvironmentError` (`2`) üretir.

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
