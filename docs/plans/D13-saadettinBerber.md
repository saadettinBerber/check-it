# `D13-saadettinBerber` — `final` adaptörleri (`cargo-mutants`, `error-prone`, `pit`)

**Kabul koşulu** `cargo-mutants`, `error-prone` ve `pit` adaptörleri `executor.rs` içine bağlanır; gerçek araç veya ağ olmadan sahte `CommandRunner` ile taban test/derleme hatası → `EnvironmentError` (`2`), Error Prone `[ERROR]` → `Severity::Error` (`1`), uyarı/hayatta kalan mutant/`NO_COVERAGE`/testsiz modül → `Severity::Warning`, izole günlük yazımı (`target/check-it/` → `git_dir/check-it/` → `temp_dir/check-it/`) ve çapraz-OS güvenlik (`std::env::join_paths`, saf Rust diff ve XML entity çözümlemesi) doğrulanır.

**Ön koşul** `D12-saadettinBerber` `main` dalına birleştirildi.

**Dal / worktree** `feat/final-adapters` (sahiplik: `crates/check-it-adapters/src/{cargo_mutants,error_prone,pit,executor}.rs` ve `crates/check-it-adapters/tests/{cargo_mutants_adapter,error_prone_adapter,pit_adapter,custom_and_executor}.rs`)

**Kapsanan refactor** [`R5`](sub-agent/R5.md)

## Test sınırı

- `crates/check-it-adapters/tests/cargo_mutants_adapter.rs`
- `crates/check-it-adapters/tests/error_prone_adapter.rs`
- `crates/check-it-adapters/tests/pit_adapter.rs`
- `crates/check-it-adapters/tests/custom_and_executor.rs`

## Kısa yolculuklar

### Y1 · `cargo-mutants` adaptörü
- **Testler:** `runs_baseline_tests_and_maps_missed_mutants_to_warnings`, `returns_env_error_and_writes_log_when_baseline_tests_fail`, `builds_synthetic_untracked_diff_without_dev_null`, `handles_mutants_exit_codes_zero_two_three_and_failures`
- **Red:** `cargo_mutants` modülü stub.
- **Green:** Önce `cargo test --workspace` çalıştırılır; başarısızlıkta tam çıktı izole `rust-final.log` dosyasına yazılıp `EnvironmentError` (`2`) döner. Değişen `.rs` dosyaları için `git diff` + saf Rust üretimi yeni dosya unified diff'i (`/dev/null` kullanmadan) geçici `.diff` dosyasına yazılır; eski `mutants.out` temizlenip `cargo mutants --in-diff <path> --output <target_or_isolated> --colors never` çağrılır. Çıkış `0`/`2`/`3` normal kabul edilir (diğerleri `rust-final.log` + `2`). `missed.txt` satırları `Severity::Warning` (`rule: "cargo-mutants"`) olarak `ScopedFindings` döner; `Cargo.toml` değiştirilmez.

### Y2 · `error-prone` adaptörü
- **Testler:** `groups_maven_modules_and_parses_error_and_warning_findings`, `returns_env_error_for_missing_pom_jars_or_plain_javac_errors`, `uses_join_paths_and_reuses_existing_classpath`
- **Red:** `error_prone` modülü stub.
- **Green:** Değişen Java dosyaları modül başına gruplanır; `pom.xml` ve iki sabit JAR (`error_prone_core`, `dataflow-errorprone`) doğrulanır (`tool_catalog.rs`). `target/classpath.txt` varsa doğrudan kullanılır, yoksa tek başına çalıştırıldığında `mvn process-test-classes dependency:build-classpath -Dmdep.outputFile=target/classpath.txt` ile üretilir. `javac` çağrısında JDK 16+ `--add-exports`/`--add-opens`, `std::env::join_paths` ile `-cp`/`-processorpath` ve tek kullanımlık `-d <temp>` kullanılır. `[Rule]` etiketli `[ERROR]`/`[WARN]` bulguları `ScopedFindings`'e çevrilir; düz derleyici hatası, çökme veya eksik araç → `EnvironmentError` (`2`).

### Y3 · `pit` adaptörü
- **Testler:** `maps_changed_main_and_test_files_to_pit_targets_excluding_it`, `runs_single_maven_command_for_build_classpath_and_pit`, `decodes_mutations_xml_and_deduplicates_no_coverage_warnings`, `warns_on_module_without_tests_and_errors_when_report_missing`
- **Red:** `pit` modülü stub.
- **Green:** Değişen `src/main/java` sınıfları ve eşleşen `*Test`/`*Tests`/`*IT` testlerinin hedef ana sınıfları çıkarılır; `test_patterns` `*IT` testlerini dışlar (`-DexcludedTestClasses=*IT`). Tek `mvn` çağrısında `process-test-classes` + `dependency:build-classpath -Dmdep.outputFile=target/classpath.txt` + hedef varsa `org.pitest:pitest-maven:1.30.2:mutationCoverage` çalıştırılır (`pitest-junit5-plugin` JAR'ı `tool_catalog.rs`'ten alınır). Maven hatası izole `java-final.log` + `EnvironmentError` (`2`) döner. `mutations.xml` saf Rust entity çözümlemesiyle (`&lt;`, `&gt;`, `&amp;`, `&quot;`, `&apos;`) ayrıştırılır; `SURVIVED`, satır başına tekilleştirilmiş `NO_COVERAGE` ve testsiz modüller `Severity::Warning` (`rule: "pit"`) döner; test dizini varken rapor eksikse `EnvironmentError` (`2`) döner.

### Y4 · `executor.rs` yönlendirmesi
- **Testler:** `executes_final_builtin_steps_through_executor`
- **Red:** `executor.rs` `"cargo-mutants"`, `"error-prone"` ve `"pit"` araçlarını `unsupported builtin tool` olarak reddediyor.
- **Green:** Üç yerleşik araç `execute_step` içine bağlanır.

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check`, `cargo tree -p check-it-core --edges normal` ve 4 zorunlu kontrol yeşil.
