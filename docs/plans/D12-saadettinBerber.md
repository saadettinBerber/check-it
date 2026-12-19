# `D12-saadettinBerber` — Faz 3 ortak sözleşme ve hazırlık

**Kabul koşulu** `check-it-core` üretim koduna sıfır değişiklikle (yalnız ArchUnit sınır tokenları güncellenir) `check-it-git` taban dal çözümlemesi (`resolve_base_branch`), `check-it-config` gömülü `final` adımları/akışları (`rust-final`, `java-final`, Embedded-only otomatik `final` seçimi) ve `check-it-adapters` paylaşılan hazırlığı (`AdapterContext::diff_base`, saf Rust akışlı `sha256.rs`, sabit `tool_catalog.rs` ve `pub mod` stub'ları) doğrulanır.

**Ön koşul** Faz 2 tamamlandı (`661adf5`).

**Dal / worktree** `feat/phase3-contracts`

**Kapsanan refactor** [`R5`](sub-agent/R5.md)

## Test sınırı

- `crates/check-it-core/tests/architecture_boundaries.rs`
- `crates/check-it-git/tests/git_scope_integration.rs`
- `crates/check-it-config/tests/layer_discovery.rs`
- `crates/check-it-adapters/src/{sha256,tool_catalog}.rs` (`#[cfg(test)] mod tests`)
- Dosya kapsamı: `crates/check-it-core/tests/architecture_boundaries.rs`, `crates/check-it-git/**`, `crates/check-it-config/**`, `crates/check-it-adapters/src/{context,clippy_config,checkstyle,java_format,sha256,tool_catalog,lib,cargo_mutants,error_prone,pit,doctor}.rs`

## Kısa yolculuklar

### Y1 · Çekirdek değişmezliği ve ArchUnit sınır tokenları
- **Testler:** `core_src_has_no_io_or_process_or_os_or_tool_names`, `core_cargo_toml_has_zero_dependencies`, `workspace_dag_flows_one_direction`
- **Red:** `FORBIDDEN_CORE_TOKENS` listesinde `"cargo-mutants"`, `"error-prone"` ve `"pitest"` yok.
- **Green:** Üç token `crates/check-it-core/tests/architecture_boundaries.rs` içine eklenir; `check-it-core` üretim koduna ve `Cargo.toml` bağımlılıklarına dokunulmaz.

### Y2 · Git taban dal çözümlemesi (`resolve_base_branch`) ve `--no-renames`
- **Testler:** `resolves_explicit_base_branch_merge_base`, `auto_detects_default_base_branch_or_returns_no_base_branch`
- **Red:** `GitError::NoBaseBranch`, `BaseBranch` ve `GitInspector::resolve_base_branch` yok; `tracked_scope_since` `--no-renames` kullanmıyor.
- **Green:** `BaseBranch { pub reference: String, pub sha: String }` ve `GitInspector::resolve_base_branch(&self, root: &Path, explicit: Option<&str>) -> Result<BaseBranch, GitError>` eklenir: `NotARepository` korunur, açık referans geçersizse `InvalidRevision` döner, verilmezse `origin/HEAD` → `main` → `master` sırası denenir ve hiçbiri yoksa `GitError::NoBaseBranch` döner (unborn `HEAD` temiz `2` hatası verir). `tracked_scope_since` içine `--no-renames` eklenir.

### Y3 · Gömülü `final` adımları ve Embedded-only otomatik akış seçimi
- **Testler:** `embedded_defaults_include_rust_and_java_final_flows`, `selects_java_final_flow_for_maven_gradle_and_java_markers`
- **Red:** `embedded_default_layer` içinde `cargo-mutants`, `error-prone`, `pit` adımları ve `rust-final`/`java-final`/`final` akışları yok.
- **Green:** `cargo-mutants` (`requires: ["cargo", "cargo-mutants", "git"]`), `pit` (`requires: ["mvn"]`) ve `error-prone` (`requires: ["java", "javac", "mvn"]`) eklenir. Gömülü akışlar: `rust-final` (`Serial(["cargo-mutants"])`, `diff_scoped: true`), `java-final` (`Serial(["pit", "error-prone"])`, `diff_scoped: true`) ve yalnız Embedded (`layers[0]`) içinde belirteçle seçilen `final` (`Cargo.toml` yokken Java belirteci varsa `java-final`, aksi hâlde `rust-final`; kullanıcı katmanındaki `flows.final` her zaman kazanır).

### Y4 · Adaptör hazırlığı (`diff_base`, `resolve_check_it_dir`, `sha256`, `tool_catalog` ve stub'lar)
- **Testler:** `sha256_matches_nist_vectors_and_streams_files`, `tool_catalog_pins_five_managed_jars_with_sha256`
- **Red:** `AdapterContext::diff_base`, `resolve_check_it_dir`, `sha256.rs`, `tool_catalog.rs` ve `cargo_mutants`/`error_prone`/`pit`/`doctor` `pub mod` stub'ları yok.
- **Green:**
  - `check-it-adapters` `check-it-git`'e bağımlı olmadan (`rank 2` yatay DAG korunur) `AdapterContext::diff_base: Option<String>` alanını taşır.
  - `pub fn resolve_check_it_dir(ctx: &AdapterContext) -> PathBuf` (`target/check-it/` → `git_dir/check-it/` → `temp_dir/check-it/`) `context.rs` içine taşınıp `lib.rs`'den dışa aktarılır; `crates/check-it-adapters/src/clippy_config.rs` ve `crates/check-it-adapters/src/checkstyle.rs` bu yardımcıyı kullanır.
  - Saf Rust akışlı FIPS 180-4 SHA-256 (`crates/check-it-adapters/src/sha256.rs`) eklenir; yeni dış crate eklenmez.
  - `tool_catalog.rs` (`pub struct ManagedJar`, `pub const MANAGED_JARS: [ManagedJar; 5]` ve isimli sabitler) beş sabit JAR kaydını (`my-setup` `origin/main:install` ile birebir) tek merkezde tutar; `crates/check-it-adapters/src/checkstyle.rs` ve `crates/check-it-adapters/src/java_format.rs` bu sabitleri kullanır:
    1. `checkstyle-14.4.0-all.jar` · `CHECKSTYLE_JAR` · `https://github.com/checkstyle/checkstyle/releases/download/checkstyle-14.4.0/checkstyle-14.4.0-all.jar` · `c0a521e54eabd1ece4ff7bd84cf231b012615745ed3aa4fb27ab0ca73097250c`
    2. `google-java-format-2.0.0-all-deps.jar` · `GOOGLE_JAVA_FORMAT_JAR` · `https://repo1.maven.org/maven2/com/google/googlejavaformat/google-java-format/2.0.0/google-java-format-2.0.0-all-deps.jar` · `c78feb48c549fa7114b7ea11db3b456808f7b371ffe84e6643a44dd2f9588639`
    3. `error_prone_core-2.52.0-with-dependencies.jar` · `ERROR_PRONE_CORE_JAR` · `https://repo1.maven.org/maven2/com/google/errorprone/error_prone_core/2.52.0/error_prone_core-2.52.0-with-dependencies.jar` · `3efb5a1d65ebcb68dd8dfb228f0c05943a551b5d740455bf166df6e0e302b6bb`
    4. `dataflow-errorprone-3.41.0-eisop1.jar` · `DATAFLOW_ERRORPRONE_JAR` · `https://repo1.maven.org/maven2/io/github/eisop/dataflow-errorprone/3.41.0-eisop1/dataflow-errorprone-3.41.0-eisop1.jar` · `10434fba4e53f55fa9c76904cde414b918932548c9dfc4e2d634ac05ff7a7d10`
    5. `pitest-junit5-plugin-1.2.3.jar` · `PITEST_JUNIT5_JAR` · `https://repo1.maven.org/maven2/org/pitest/pitest-junit5-plugin/1.2.3/pitest-junit5-plugin-1.2.3.jar` · `d3e2fcc8db5fd52c0c4ac2fe0d937e64da3df39b657093a1581b5fd463f9be64`
  - `lib.rs` içine `pub mod cargo_mutants; pub mod error_prone; pub mod pit; pub mod doctor;` stub'ları açılır ki `D13` ve `D14` paralel worktree'lerde sıfır dosya çakışmasıyla çalışsın.

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `architecture_boundaries.rs`, `cargo tree -p check-it-core --edges normal`, `rust-check` ve 4 zorunlu kontrol yeşil.
