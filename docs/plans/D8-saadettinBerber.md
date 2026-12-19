# `D8-saadettinBerber` — Faz 2 ortak sözleşme ve hazırlık

**Kabul koşulu** `check-it-core` (`FormatMode`, `max_body: Option<NonZeroUsize>`, `ToolOutcome::ScopedFindings`, `shadow_rules` birleştirme + tekilleştirme ve ArchUnit tarzı sınır testleri), `check-it-platform` (`PlatformDirs::data_dir` + `PlatformDirInputs::data_base` + `CHECK_IT_DATA_DIR`), `check-it-config` (gömülü `rust-check`/`java-check`, Java adımları/gölgeleme kuralları ve Embedded proje belirteci seçimi) ve `check-it-adapters` paylaşılan hazırlık (`AdapterContext`, `write_file_idempotent_atomic`, `resolve_tool_jar`, `pub mod` stub'ları) ile `pipeline.rs` uyumluluğu doğrulanır.

**Ön koşul** Faz 1 tamamlandı (`ff574a7`).

**Dal / worktree** `feat/phase2-contracts`

**Kapsanan refactor** [`R4`](sub-agent/R4.md)

## Test sınırı

- `crates/check-it-core/tests/architecture_boundaries.rs` (ArchUnit tarzı sınır testleri)
- `crates/check-it-core/src/{config,plan}.rs` (`#[cfg(test)] mod tests`)
- `crates/check-it-platform/tests/platform_dirs.rs`
- `crates/check-it-config/tests/layer_discovery.rs`
- `crates/check-it-adapters/src/context.rs` (`#[cfg(test)] mod tests`)

## Kısa yolculuklar

### Y1 · Çekirdek sözleşmeleri ve ArchUnit tarzı sınır testleri
- **Testler:** `propagates_format_mode_and_max_body_into_execution_plan`, `appends_and_deduplicates_shadow_rules_across_layers`, `core_has_zero_dependencies_and_no_io_or_tool_names`, `workspace_dag_flows_one_direction`
- **Red:** `FormatMode`, `max_body`, `ToolOutcome::ScopedFindings`, `shadow_rules` ekleme+tekilleştirme ve `architecture_boundaries.rs` yok.
- **Green:** `FormatMode` (`CheckOnly`, `Apply`), `max_body: Option<NonZeroUsize>`, `ToolOutcome::ScopedFindings(Vec<Finding>)` eklenir; `merge_layers` `shadow_rules` listesini ekle+tekilleştir olarak birleştirir; `architecture_boundaries.rs` sıfır bağımlılık, sıfır I/O, sıfır dil/araç/OS adı ve tek yönlü DAG'ı her `cargo test --locked` koşusunda doğrular.

### Y2 · Platform `data_dir` ve `CHECK_IT_DATA_DIR`
- **Testler:** `resolves_default_data_dir_for_macos_linux_and_windows`, `respects_data_dir_override_and_ignores_blank_override`
- **Red:** `PlatformDirs::data_dir`, `PlatformDirInputs::data_base`, `PlatformDirOverrides::data_dir` ve `CHECK_IT_DATA_DIR` yok.
- **Green:** macOS `~/Library/Application Support/check-it`, Linux `~/.local/share/check-it`, Windows `%LOCALAPPDATA%\check-it` eklenir; `data_base` ve `CHECK_IT_DATA_DIR` desteklenir, boş override yok sayılır.

### Y3 · Gömülü `rust-check`/`java-check` ve Embedded-only otomatik seçim
- **Testler:** `embedded_defaults_include_rust_and_java_flows_with_shadow_rules`, `selects_java_check_flow_for_maven_gradle_and_java_source_markers`
- **Red:** Gömülü katmanda Java adımları/gölgeleme/proje belirtecinden `check` akışı seçimi yok.
- **Green:** `embedded_default_layer` içine `rust-check`, `java-check`, `google-java-format` (`requires: ["java"]`), `checkstyle` (`requires: ["java"]`), `law-of-demeter` (`requires: []` — Maven yoksa/hedef yoksa `preflight` `2` vermesin) ve Java `shadow_rules` (`methodLengthError` → `methodLengthWarning`, `statementCountError` → `methodLengthWarning`) eklenir. Otomatik seçim yalnız `Embedded` (`layers[0]`) içinde çalışır: `Cargo.toml` yokken `pom.xml`/`build.gradle`/`build.gradle.kts`/`src/main/java` varsa `java-check`, aksi hâlde `rust-check`.

### Y4 · Adaptör paylaşılan yardımcıları, `pub mod` stub'ları ve `pipeline.rs` uyumu
- **Testler:** `resolves_tool_jar_from_env_then_data_dir_then_legacy_dir`, `writes_file_idempotently_and_atomically`
- **Red:** `resolve_tool_jar`, `write_file_idempotent_atomic`, `pub mod` stub'ları ve `pipeline.rs` `ScopedFindings` dalı yok.
- **Green:** `AdapterContext` (`data_dir`, `diff_scope`, `format_mode`, `max_body` — `scope_mode` `PlanStep`'ten okunur, tekrarlanmaz); `write_file_idempotent_atomic(dir, file_name, bytes)` `context.rs`'ye taşınıp `clippy_config.rs` tarafından da kullanılır; `JarLookup` ile `resolve_tool_jar`; `lib.rs`'de `pub mod java_format; pub mod java_ast; pub mod checkstyle; pub mod law_of_demeter;`; `pipeline.rs` ve adaptör testleri güncellenerek workspace yeşil tutulur.

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `architecture_boundaries.rs`, `cargo tree -p check-it-core --edges normal`, `rust-check` ve 4 zorunlu kontrol yeşil.
