# check-it geliştirme kararları

**Hedef dal** `main`

**Geliştirme dili** Rust

**20 Aralık 2026** · **Faz 1 (`ff574a7`, `75/75` test) ve Faz 2 (`D8`–`D11`, `R4`: `84a776c`, ArchUnit sınır testleri, dogfooding, `R4` sonrası belgesiz okuma: `07ed13a`, `117/117` test yeşil) tamamlandı ve `main` dalına birleştirildi.** **Faz 3 planı onaylandı ve inceleme bulguları işlendi** (`D12`–`D15`, `R5`, Linux Docker doğrulaması ve `R5` sonrası belgesiz okuma — `final`, `doctor` ve SHA-256 doğrulamalı otomatik JAR kurulumu).

## Kaynaklar

| Kaynak | Erişim | Konum |
|---|---|---|
| Proje kuralları | Markdown | [AGENTS.md](../AGENTS.md) |
| Mimari tasarım | Markdown | [architecture.md](architecture.md) |
| Proje sözlüğü | Markdown | [DICTIONARY.md](DICTIONARY.md) |
| Araştırma bulguları | Markdown | [research.md](plans/research.md) |
| Kodlama ilkeleri | Bilgi bankası (`kb`) | `coding-principles` (`kb coding-principles`) |
| *Effective Rust* | Kitap ve denetim | Kitap maddeleri (ör. Item 25–26) ve değişen kodda `rust-check` |
| `rust-development` | Proje dışı rehber | `docs/clean-code.md`, `docs/google-rust.md`, `docs/proje-yapisi.md` |
| Mevcut referans betikler | Git (`origin/main`) | `my-setup` (`bin/java-check`, `bin/java-final`, `bin/rust-check`, `bin/rust-final`, `rust/clippy.toml`) |

## Geliştirme standartları

| Karar | Seçim |
|---|---|
| Yolculuk biçimi | Kısa (her iş için `docs/plans/D<n>-saadettinBerber.md` bağlı) |
| Geliştirme modeli | Ardışık Red ve Green (TDD) |
| Ajan kullanımı | İş başına ajan (bağımsız paralel işlerde ayrı worktree ve ayrı ajan) |
| Alt ajan modeli | Helium (geliştirme, refactor ve belgesiz okuma alt ajanları) |
| Çalışma düzeni | Bağımsız crate'ler `paralel worktree` (`D2-saadettinBerber`+`D3-saadettinBerber` ve `D4-saadettinBerber`+`D5-saadettinBerber` paralel); bağımlı işler sıralı |
| Dal ve worktree adları | Açık ve konuya özel (`feat/...`, `fix/...`, `refactor/...`); kullanıcı adı yer almaz (`AGENTS.md` kuralı öncelikli) |
| Çatışma çözümü | `dur ve bildir` |
| Refactoring | Zorunlu planlı noktalar (`R1`–`R5`) — her iş bir `R<n>` noktasına bağlıdır |
| Green denetimi | Etkilenen testler + `rust-check` + `cargo tree -p check-it-core --edges normal` (sıfır dış bağımlılık) + depo kökünde `cargo check --locked`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` |
| Refactor denetimi | `rust-check --class` / `rust-check --since <taban>` (gerekirse `--strict`) + `cargo tree -p check-it-core --edges normal` + tüm workspace testleri ve 4 zorunlu kontrol |
| Belgesiz okuma | `R3` (Faz 1), `R4` (Faz 2) ve `R5` (Faz 3) sonrası test okunurluğu (`clean-code-test-readability`) |
| Final | `check-it` kendi deposunda koşulmaz; ürün özelliği olarak Faz 3'te (`check-it final`) geliştirilir |
| Mutation testing | `check-it` kendi deposunda koşulmaz; `cargo-mutants` ve PIT adaptörleri Faz 3'te geliştirilir |

## Yapılacak işler

| İş | Kabul koşulu | Durum |
|---|---|---|
| [`D1-saadettinBerber`](plans/D1-saadettinBerber.md) — Workspace ve 6 crate iskeleti | `Cargo.toml` (`edition = "2024"`, `resolver = "3"`, `publish = false`), 6 crate iskeleti (`check-it-core` sıfır dış bağımlılık), `[[bin]] name = "check-it"`, `.gitignore` ve `Cargo.lock` (`serde_yaml_ng` dahil) hazırlanır; `cargo tree -p check-it-core --edges normal` ve 4 zorunlu kontrol yeşil geçer. | Tamamlandı (`R1`: `f5aeb9f`) |
| [`D2-saadettinBerber`](plans/D2-saadettinBerber.md) — `check-it-core`: saf çekirdek model | OS'siz `ConfigLayer`/`EffectiveConfig` birleştirme (`kind` değişim reddi, `EnvPatch::Set`/`Remove`), `StepKind`/`StepSpec`/`FlowSpec`/`ExecutionPlan` (`diff_scoped`), `LineRange`/`Location`/`DiffScope` filtreleme, açık kural çifti tabanlı gölgeleme/tekilleştirme/biçim indirgeme, `Report`/`FileGroup`/`--strict`/`ExitOutcome` (`0`/`1`/`2`) ve ayrık `WarningLogEntry`/`PrunePlan` saf birim testleriyle (`#[cfg(test)] mod tests`) doğrulanır. | Tamamlandı (`R1`: `f5aeb9f`) |
| [`D3-saadettinBerber`](plans/D3-saadettinBerber.md) — `check-it-platform`: platform sınırı | Yol normalizasyonu (`/` + Windows `\\?\` önek temizliği + kanonik/sözcüksel fallback), `TargetOs` + `PlatformDirs::for_os_with_overrides`, `PATH` zenginleştirme + `.exe`/`.cmd`/`.bat` keşfi, `CommandRunner: Send + Sync` ve `SystemCommandRunner` (`argv`/`sh -c`/`cmd /C`, süreç-bazlı `Command::env`, `SpawnNotFound`, `TerminatedBySignal`) birim ve çapraz-OS mantık testleriyle doğrulanır. | Tamamlandı (`R1`: `f5aeb9f`) |
| [`D4-saadettinBerber`](plans/D4-saadettinBerber.md) — `check-it-git`: Git diff ve worktree | Unified diff `-U0 --relative` ayrıştırma (saf silme `(start, start+1)` ve `+++ b/` sondaki `\t` temizliği), repo/worktree kökü, izlenmeyen dosyalar, `merge-base`, boş repo (unborn `HEAD` → izlenmeyen dosyalar yeni), geçersiz `--since` ve git dışı dizin tipli hataları birim + geçici yerel git/`git worktree add` entegrasyon testleriyle (`tests/`) doğrulanır. | Tamamlandı (`R2`: `f12db05`) |
| [`D5-saadettinBerber`](plans/D5-saadettinBerber.md) — `check-it-config`: YAML/JSON ve 4 katman | YAML/JSON ayrıştırma, katman başına en fazla 1 dosya (`.yaml`/`.yml`/`.json` çakışma reddi), `schema_version = 1`, `#[serde(deny_unknown_fields)]`, `StepKind` (`builtin`/`custom` — `argv`/`shell`), `working_dir` mutlak yol/`..` kaçış reddi ve 4 katmanlı keşif (Global → Proje → `<git-dir>/check-it.yaml` → `<worktree>/.check-it.local.yaml`) ile **katman bazında** `os.<aktif_os>` düzleştirmesi (`TargetOs`) birim + geçici dizin testleriyle (`tests/`) doğrulanır. | Tamamlandı (`R2`: `f12db05`) |
| [`D6-saadettinBerber`](plans/D6-saadettinBerber.md) — `check-it-adapters`: Rust ve `custom` adaptörleri | `rustfmt` diff ayrıştırma/dosya başına indirgeme, `clippy` JSON (`too_many_lines` `5..=20` WARN / `>20` ERROR, test/bench muafiyeti, dize/yorum farkındalı `item_end`, derleme hatası → `2`), gömülü `clippy.toml` varsayılanları (`my-setup` `origin/main:rust/clippy.toml`) + idempotent/benzersiz geçici atomik `rename` (`Command::env("CLIPPY_CONF_DIR", ...)`), `custom` `argv`/`shell` çıkış kodu/sinyal eşlemesi ve `std::thread::scope` plan-sıralı paralellik + panik yakalama thread-safe sahte `CommandRunner` ve `tests/fixtures/` ile doğrulanır. | Tamamlandı (`R3`: `075c79d`) |
| [`D7-saadettinBerber`](plans/D7-saadettinBerber.md) — `check-it-cli`: CLI ve uçtan uca doğrulama | `[[bin]] name = "check-it"` (`clap`: `check` `--class`/`--since`/`--strict`, `run <akış>`), doğru sıra (config → plan → preflight → diff-kapsamlıysa git → adaptörler → rapor), `stdout`/`stderr` kesin ayrımı, tüm ortam/yapılandırma/I/O hatalarının `stderr` + `ExitCode::from(2)` dönmesi, uyarı günlüğü yazma/her çalışmada 7 gün budama (`CARGO_TARGET_DIR`/`target_directory` → `<git-dir>` → temp), `--strict` altında günlük yazılmaması ve `tests/` altında `CARGO_BIN_EXE_check-it` + geçici git/worktree + stub araç testleri doğrulanır. | Tamamlandı (`R3`: `075c79d`, okunurluk: `01fd3e8`) |

## Faz 2 — Yapılacak işler (Java adaptörleri, `--format` ve `--max-body`)

| İş | Kabul koşulu | Durum |
|---|---|---|
| [`D8-saadettinBerber`](plans/D8-saadettinBerber.md) — Faz 2 ortak sözleşme ve ArchUnit sınır testleri | `check-it-core` (`FormatMode`, `max_body`, `ToolOutcome::ScopedFindings`, `shadow_rules` birleştirme+tekilleştirme, `tests/architecture_boundaries.rs`), `check-it-platform` (`data_dir`, `data_base`, `CHECK_IT_DATA_DIR`), `check-it-config` (gömülü `rust-check`/`java-check`, `law-of-demeter` `requires: []`, Java `shadow_rules`, Embedded-only proje belirteci seçimi) ve `check-it-adapters` paylaşılan hazırlık (`AdapterContext`, `write_file_idempotent_atomic`, `resolve_tool_jar`, `pub mod` stub'ları) + `pipeline.rs` uyumu doğrulanır. | Tamamlandı (`R4`: `84a776c`) |
| [`D9-saadettinBerber`](plans/D9-saadettinBerber.md) — Biçimlendirme adaptörleri (`rustfmt` + `google-java-format`) | `rustfmt` `FormatMode::Apply` (`cargo fmt --all`) ve `google-java-format` (`--add-exports`, `--aosp`, `--lines`, saf Rust CRLF/`\` satır farkı, `--replace`, eksik JAR → `2`) dış bağımlılık eklemeden sahte `CommandRunner` testleriyle doğrulanır. | Tamamlandı (`R4`: `84a776c`) |
| [`D10-saadettinBerber`](plans/D10-saadettinBerber.md) — Java analiz adaptörleri (`java_ast`, `checkstyle`, `law-of-demeter`) | Checkstyle `-t` AST (hata → `2`), gömülü `checkstyle.xml`/`checkstyle-test.xml` + `--max-body <N>` (doğrudan `N`) + `java-check-suppressions.xml` (`-p`) + metot/sınıf-satırı kapsamı (`ScopedFindings`) ve `law-of-demeter` (Maven/main yoksa atlama, `classpath.txt` varsa `mvn` çağırmama, yoksa hazırlama, `Violation:` ayrıştırma → `ScopedFindings`) doğrulanır. | Tamamlandı (`R4`: `84a776c`) |
| [`D11-saadettinBerber`](plans/D11-saadettinBerber.md) — CLI (`--format`, `--max-body`) ve Java uçtan uca testleri | `executor.rs` Java araçları + `run_format_pass`; `check-it-cli` `--format` (0 diff → atla, format hatası → `2`, format sonrası re-diff) ve `--max-body <N>` (`0` → `2`); `tests/java_integration.rs` temiz `0`, hata `1`, ortam `2`, gölgeleme, `--class`, `--strict` ve `git status` temizliğini doğrular. | Tamamlandı (`R4`: `84a776c`, okunurluk: `07ed13a`) |

## Faz 3 — Yapılacak işler (`final`, `doctor` ve Linux Docker doğrulaması)

| İş | Kabul koşulu | Durum |
|---|---|---|
| [`D12-saadettinBerber`](plans/D12-saadettinBerber.md) — Faz 3 ortak sözleşme ve hazırlık | `check-it-core` üretim kodunda sıfır değişiklik (ArchUnit tokenları güncellenir), `check-it-git` `resolve_base_branch`, `check-it-config` gömülü `rust-final`/`java-final`/Embedded-only `final` seçimi ve `check-it-adapters` (`AdapterContext::diff_base`, saf Rust `sha256.rs`, 5 sabit JAR'lı `tool_catalog.rs`, `pub mod` stub'ları) doğrulanır. | Doğrulandı (`R5` bekliyor) |
| [`D13-saadettinBerber`](plans/D13-saadettinBerber.md) — `final` adaptörleri (`cargo-mutants`, `error-prone`, `pit`) | Taban test/derleme hatası → `2` + izole günlük; Error Prone `[ERROR]` → `1`; uyarılar/mutant/`NO_COVERAGE`/testsiz modül → `Severity::Warning`; saf Rust diff ve XML entity çözümlemesi + `std::env::join_paths` + `executor.rs` yönlendirmesi doğrulanır. | Doğrulandı (`R5` bekliyor) |
| [`D14-saadettinBerber`](plans/D14-saadettinBerber.md) — `doctor` ve SHA-256 doğrulamalı otomatik JAR kurulumu | `verify_managed_jar`, `install_managed_jar` (`curl` + akışlı SHA-256 + RAII `.part` temizliği + atomik `rename`) ve `run_doctor` sahte `CommandRunner` testleriyle doğrulanır. | Doğrulandı (`R5` bekliyor) |
| [`D15-saadettinBerber`](plans/D15-saadettinBerber.md) — CLI (`final`, `doctor`) ve uçtan uca testler | `check-it final [base-branch]` (`merge-base`, `ScopeMode::WholeFile`, 0 değişiklik → `0`) ve `check-it doctor [--install] [--all]` uçtan uca `tests/{final_integration,doctor_integration}.rs` ile doğrulanır. | Doğrulandı (`R5` bekliyor) |

## Faz 3 — Çalışma sırası

| Sıra | İş | Worktree | Ön koşul |
|---|---|---|---|
| 15 | `D12-saadettinBerber` | `feat/phase3-contracts` | Faz 2 tamamlandı (`661adf5`); Faz 3 planı onaylandı |
| 16 | `D13-saadettinBerber` | `feat/final-adapters` | `D12-saadettinBerber` `main` üzerinde doğrulandı |
| 16 | `D14-saadettinBerber` | `feat/doctor-installer` | `D12-saadettinBerber` `main` üzerinde doğrulandı |
| 17 | `D15-saadettinBerber` | `feat/phase3-cli` | `D13-saadettinBerber` ve `D14-saadettinBerber` `main` dalına birleştirildi |
| 18 | [`R5`](plans/sub-agent/R5.md) — Faz 3 refactor, dogfooding ve Linux Docker doğrulaması | `main` | `D15-saadettinBerber` `main` dalına birleştirildi |
| 19 | Belgesiz okuma — Faz 3 test okunurluğu (`clean-code-test-readability`) | `main` | `R5` tamamlandı |

## Faz 3 — Birleştirme kuralları

- **Ortak taban:** Grup 16 (`D13-saadettinBerber`, `D14-saadettinBerber`) `D12-saadettinBerber` birleştirme commit'inden ayrılır.
- **Dosya sahipliği:** `D13-saadettinBerber` yalnız `crates/check-it-adapters/src/{cargo_mutants,error_prone,pit,executor}.rs` ve `crates/check-it-adapters/tests/{cargo_mutants_adapter,error_prone_adapter,pit_adapter,custom_and_executor}.rs`; `D14-saadettinBerber` yalnız `crates/check-it-adapters/src/doctor.rs` ve `crates/check-it-adapters/tests/doctor.rs` dosyalarına yazar.
- **Birleştirme sırası:** Önce `D13-saadettinBerber`, ardından `D14-saadettinBerber`; çatışma politikası `dur ve bildir`; alt ajan modeli **Helium**.
- **Birleşik doğrulama:** Her birleştirme sonrası `cargo tree -p check-it-core --edges normal`, 4 `cargo ... --locked` kontrolü ve `rust-check --since <taban>`; `R5` adımında ek olarak `rustory-d7-trixie:linux` Docker doğrulaması koşulur.

## Faz 2 — Çalışma sırası

| Sıra | İş | Worktree | Ön koşul |
|---|---|---|---|
| 10 | `D8-saadettinBerber` | `feat/phase2-contracts` | Faz 1 tamamlandı (`ff574a7`); Faz 2 planı onaylandı |
| 11 | `D9-saadettinBerber` | `feat/format-adapters` | `D8-saadettinBerber` `main` üzerinde doğrulandı |
| 11 | `D10-saadettinBerber` | `feat/java-analysis-adapters` | `D8-saadettinBerber` `main` üzerinde doğrulandı |
| 12 | `D11-saadettinBerber` | `feat/phase2-cli` | `D9-saadettinBerber` ve `D10-saadettinBerber` `main` dalına birleştirildi |
| 13 | [`R4`](plans/sub-agent/R4.md) — Faz 2 uçtan uca refactor ve kendi deposunda deneme | `main` | `D11-saadettinBerber` `main` dalına birleştirildi |
| 14 | Belgesiz okuma — Faz 2 test okunurluğu (`clean-code-test-readability`) | `main` | `R4` tamamlandı |

## Faz 2 — Birleştirme kuralları

- **Ortak taban:** Grup 11 (`D9-saadettinBerber`, `D10-saadettinBerber`) `D8-saadettinBerber` birleştirme commit'inden ayrılır.
- **Dosya sahipliği:** `D9-saadettinBerber` yalnız `crates/check-it-adapters/src/{rustfmt,java_format}.rs` ve `crates/check-it-adapters/tests/{rustfmt_adapter,java_format_adapter}.rs`; `D10-saadettinBerber` yalnız `crates/check-it-adapters/src/{java_ast,checkstyle,law_of_demeter}.rs`, `crates/check-it-adapters/assets/{checkstyle,checkstyle-test}.xml` ve `crates/check-it-adapters/tests/{java_ast,checkstyle_adapter,law_of_demeter_adapter}.rs` dosyalarına yazar.
- **Birleştirme sırası:** Önce `D9-saadettinBerber`, ardından `D10-saadettinBerber`; çatışma politikası `dur ve bildir`; alt ajan modeli **Helium**.
- **Birleşik doğrulama:** Her birleştirme sonrası `cargo tree -p check-it-core --edges normal`, 4 `cargo ... --locked` kontrolü ve `rust-check --since <taban>`.

## Çalışma sırası

| Sıra | İş | Worktree | Ön koşul |
|---|---|---|---|
| 1 | `D1-saadettinBerber` | `main` | Plan onaylandı; `git init` ve ilk commit hazır |
| 2 | `D2-saadettinBerber` | `feat/core-domain` | `D1-saadettinBerber` `main` üzerinde doğrulandı |
| 2 | `D3-saadettinBerber` | `feat/platform-boundary` | `D1-saadettinBerber` `main` üzerinde doğrulandı |
| 3 | [`R1`](plans/sub-agent/R1.md) — `D1-saadettinBerber`, `D2-saadettinBerber`, `D3-saadettinBerber` birleşik refactor | `main` | `D2-saadettinBerber` ve `D3-saadettinBerber` `main` dalına birleştirildi |
| 4 | `D4-saadettinBerber` | `feat/git-diff-scope` | `R1` tamamlandı |
| 4 | `D5-saadettinBerber` | `feat/config-layers` | `R1` tamamlandı |
| 5 | [`R2`](plans/sub-agent/R2.md) — `D4-saadettinBerber` ve `D5-saadettinBerber` birleşik refactor | `main` | `D4-saadettinBerber` ve `D5-saadettinBerber` `main` dalına birleştirildi |
| 6 | `D6-saadettinBerber` | `feat/rust-and-command-adapters` | `R2` tamamlandı |
| 7 | `D7-saadettinBerber` | `feat/cli-orchestration` | `D6-saadettinBerber` `main` dalına birleştirildi |
| 8 | [`R3`](plans/sub-agent/R3.md) — `D6-saadettinBerber`, `D7-saadettinBerber` ve Faz 1 uçtan uca refactor + kendi deposunda deneme | `main` | `D7-saadettinBerber` `main` dalına birleştirildi |
| 9 | Belgesiz okuma — Faz 1 test okunurluğu (`clean-code-test-readability`) | `main` | `R3` tamamlandı |

## Birleştirme kuralları

- **Ortak taban:** Grup 2 (`D2-saadettinBerber`, `D3-saadettinBerber`) `D1-saadettinBerber` commit'inden; Grup 4 (`D4-saadettinBerber`, `D5-saadettinBerber`) `R1` commit'inden ayrılır. Taban commit her grup başlatılmadan önce sabitlenir.
- **Crate / dosya sahipliği:** Grup 2'de `D2-saadettinBerber` yalnız `crates/check-it-core/**`, `D3-saadettinBerber` yalnız `crates/check-it-platform/**`; Grup 4'te `D4-saadettinBerber` yalnız `crates/check-it-git/**`, `D5-saadettinBerber` yalnız `crates/check-it-config/**` dosyalarına yazar. Ortak kök `Cargo.toml` ve `Cargo.lock` değişikliği gerekirse yalnız `main` birleştirme sahibi uygular.
- **Birleştirme sırası:** Grup 2'de önce `D2-saadettinBerber`, ardından `D3-saadettinBerber`; Grup 4'te önce `D4-saadettinBerber`, ardından `D5-saadettinBerber` birleştirilir.
- **Çatışma politikası:** `dur ve bildir` — çakışma oluşursa otomatik karar alınmaz, kullanıcıya raporlanır.
- **Birleşik doğrulama:** Her birleştirme sonrasında `main` üzerinde `cargo tree -p check-it-core --edges normal` ve 4 zorunlu kontrol (`cargo check --locked`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`) birlikte çalıştırılır; `R1`, `R2` ve `R3` noktalarında kapsamlı refactor kontrolü ve `rust-check --since <taban>` koşulur.
