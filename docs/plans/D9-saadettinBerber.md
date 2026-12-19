# `D9-saadettinBerber` — Biçimlendirme adaptörleri (`rustfmt` + `google-java-format`)

**Kabul koşulu** `rustfmt` `FormatMode::Apply` (`cargo fmt --all`) desteği ve `google-java-format` (`--aosp`, `--skip-sorting-imports`, `--skip-removing-unused-imports`, değişen satırlara `--lines`, saf Rust satır farkı + Windows CRLF/`\` desteği, `--replace`, eksik JAR/hata → `EnvironmentError`) dış bağımlılık eklemeden thread-safe sahte `CommandRunner` testleriyle doğrulanır.

**Ön koşul** `D8-saadettinBerber` `main` üzerinde doğrulandı.

**Dal / worktree** `feat/format-adapters` (sahiplik: yalnız `crates/check-it-adapters/src/{rustfmt,java_format}.rs` ve `crates/check-it-adapters/tests/{rustfmt_adapter,java_format_adapter}.rs`; `Cargo.toml`/`Cargo.lock` değişmez)

**Kapsanan refactor** [`R4`](sub-agent/R4.md)

## Test sınırı

Sahte (`Send + Sync`) `CommandRunner` ve `tempfile::TempDir` ile gerçek `java`/`cargo fmt` kurulumu olmadan doğrulanır.

## Kısa yolculuklar

### Y1 · `rustfmt` `FormatMode::Apply`
- **Testler:** `applies_cargo_fmt_when_format_mode_is_apply`, `returns_environment_error_when_cargo_fmt_apply_fails`
- **Red:** `run_rustfmt` `FormatMode::Apply` kipinde `--check` yerine `cargo fmt --all` çalıştırmıyor.
- **Green:** `FormatMode::Apply` altında `--check` argümanı çıkarılır (`cargo fmt --all`, özel `step.args` içindeki `--check` da elenir); çıkış `0` temiz, aksi hâlde `ToolOutcome::EnvironmentError`.

### Y2 · `google-java-format` `CheckOnly` ve saf Rust satır farkı
- **Testler:** `filters_changed_java_sources_and_formats_line_ranges`, `reports_changed_lines_without_external_diff_tool`, `returns_environment_error_when_formatter_jar_is_missing`
- **Red:** `run_java_format` boş stub; `--lines` aralıkları ve saf Rust satır farkı yok.
- **Green:** Yalnız `src/{main,test}/java/**/*.java` (`package-info.java`/`module-info.java` hariç) alınır; `--add-exports=jdk.compiler/com.sun.tools.javac.{api,code,file,parser,tree,util}=ALL-UNNAMED` ve `-jar <gjf.jar> --aosp --skip-sorting-imports --skip-removing-unused-imports` koşulur; `CheckOnly` kipinde dönen metin orijinal dosyayla saf Rust'ta (CRLF ve `\` normalleştirilerek) karşılaştırılıp `ToolOutcome::ScopedFindings` (`FindingKind::Format`, `Severity::Error`) döndürülür.

### Y3 · `google-java-format` `Apply`
- **Testler:** `passes_replace_flag_in_format_apply_mode`, `returns_environment_error_when_java_formatter_exits_nonzero`
- **Red:** `FormatMode::Apply` kipinde `--replace` aktarılmıyor.
- **Green:** `Apply` kipinde `--replace` ile çalıştırılır; sıfır dışı çıkış veya `PlatformError` → `ToolOutcome::EnvironmentError`.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır; `Cargo.toml`/`Cargo.lock` değişmedi.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
