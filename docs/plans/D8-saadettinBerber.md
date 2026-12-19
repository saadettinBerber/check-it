# `D8-saadettinBerber` — Faz 2 ortak sözleşme ve hazırlık

**Kabul koşulu** `check-it-core` (`FormatMode`, `max_body: Option<NonZeroUsize>` — sıfır dil adı, sıfır dış bağımlılık), `check-it-platform` (`PlatformDirs::data_dir` + override), `check-it-config` (gömülü `rust-check`/`java-check` akışları, Java adımları/gölgeleme kuralları, proje belirtecinden otomatik `check` akışı seçimi) ve `check-it-adapters` paylaşılan hazırlık (`AdapterContext`, `write_file_idempotent_atomic`, `resolve_tool_jar`, boş modül stub'ları) doğrulanır.

**Ön koşul** Faz 1 tamamlandı (`ff574a7`).

**Dal / worktree** `feat/phase2-contracts`

**Kapsanan refactor** [`R4`](sub-agent/R4.md)

## Test sınırı

- `crates/check-it-core/src/plan.rs` (`#[cfg(test)] mod tests`)
- `crates/check-it-platform/tests/platform_dirs.rs`
- `crates/check-it-config/tests/layer_discovery.rs`
- `crates/check-it-adapters/src/context.rs` (`#[cfg(test)] mod tests`)

## Kısa yolculuklar

### Y1 · Çekirdek plan alanları (`FormatMode`, `max_body`)
- **Testler:** `propagates_format_mode_and_max_body_into_execution_plan`
- **Red:** `FormatMode` (`CheckOnly`, `Apply`) ve `max_body: Option<NonZeroUsize>` `RunOptions`/`ExecutionPlan` içinde yok.
- **Green:** `FormatMode` ve `max_body` eklenir; iç `enum`'larda `#[non_exhaustive]` kullanılmaz; `cargo tree -p check-it-core --edges normal` sıfır dış bağımlılık gösterir.

### Y2 · Platform `data_dir`
- **Testler:** `resolves_default_data_dir_for_macos_linux_and_windows`, `respects_data_dir_override_and_ignores_blank_override`
- **Red:** `PlatformDirs::data_dir` ve `PlatformDirOverrides::data_dir` yok.
- **Green:** macOS `~/Library/Application Support/check-it`, Linux `~/.local/share/check-it`, Windows `%LOCALAPPDATA%\check-it` eklenir; boş override yok sayılır.

### Y3 · Config gömülü `rust-check` / `java-check` ve otomatik `check` seçimi
- **Testler:** `embedded_defaults_include_rust_and_java_flows_with_shadow_rules`, `selects_java_check_flow_for_maven_and_gradle_projects_when_unset`
- **Red:** Gömülü katmanda Java adımları, gölgeleme kuralları ve proje belirtecinden `check` akışı seçimi yok.
- **Green:** `embedded_default_layer` içine `rust-check`, `java-check`, `google-java-format`, `checkstyle`, `law-of-demeter` ve Java `shadow_rules` (`methodLengthError` → `methodLengthWarning`, `statementCountError` → `methodLengthWarning`) eklenir. `.check-it.yaml` `flows.check` tanımlamıyorsa `Cargo.toml` → `rust-check`, `pom.xml`/`build.gradle`/`src/main/java` → `java-check` seçilir.

### Y4 · Adaptör paylaşılan yardımcıları ve paralel modül stub'ları
- **Testler:** `resolves_tool_jar_from_env_then_data_dir_then_legacy_dir`, `writes_file_idempotently_and_atomically`
- **Red:** `resolve_tool_jar` ve `write_file_idempotent_atomic` ortak yardımcıları yok.
- **Green:** `AdapterContext` (`data_dir`, `diff_scope`, `scope_mode`, `format_mode`, `max_body`) genişletilir; `context.rs` içinde `resolve_tool_jar` ve `write_file_idempotent_atomic` çıkarılır; `lib.rs` içinde boş `java_format`, `java_ast`, `checkstyle`, `law_of_demeter` modülleri açılır (`D9` ve `D10` çakışmadan paralel çalışabilsin).

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `cargo tree -p check-it-core --edges normal`, `rust-check` ve 4 zorunlu kontrol yeşil.
