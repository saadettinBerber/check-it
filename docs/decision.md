# check-it geliştirme kararları

**Hedef dal** `main`

**Geliştirme dili** Rust

**20 Aralık 2026** · **Faz 1 (`ff574a7`, `75/75` test), Faz 2 (`661adf5`, `117/117` test) ve Faz 3 (`a3fa746`, `161/161` test, Linux Docker `rustory-d7-trixie:linux` doğrulandı) tamamlandı ve `main` dalına birleştirildi.**

## Kaynaklar

| Kaynak | Erişim | Konum |
|---|---|---|
| Proje kuralları | Markdown | [AGENTS.md](../AGENTS.md) |
| Mimari tasarım | Markdown | [architecture.md](architecture.md) |
| Proje sözlüğü | Markdown | [DICTIONARY.md](DICTIONARY.md) |
| Araştırma bulguları | Markdown | [research.md](research.md) |
| Kodlama ilkeleri | Bilgi bankası (`kb`) | `coding-principles` (`kb coding-principles`) |
| *Effective Rust* | Kitap ve denetim | Kitap maddeleri (ör. Item 25–26) ve değişen kodda `rust-check` |
| `rust-development` | Proje dışı rehber | `docs/clean-code.md`, `docs/google-rust.md`, `docs/proje-yapisi.md` |
| Mevcut referans betikler | Git (`origin/main`) | `my-setup` (`bin/java-check`, `bin/java-final`, `bin/rust-check`, `bin/rust-final`, `rust/clippy.toml`, `install`) |

## Geliştirme standartları

| Karar | Seçim |
|---|---|
| Yolculuk biçimi | Kısa (aktif işler için plan belgeleri `docs/plans/` altında açılır ve faz kapanışında temizlenir) |
| Geliştirme modeli | Ardışık Red ve Green (TDD) |
| Ajan kullanımı | İş başına ajan (bağımsız paralel işlerde ayrı worktree ve ayrı ajan) |
| Alt ajan modeli | Helium (geliştirme, refactor ve belgesiz okuma alt ajanları) |
| Çalışma düzeni | Bağımsız crate/dosya dilimleri `paralel worktree`; bağımlı işler sıralı |
| Dal ve worktree adları | Açık ve konuya özel (`feat/...`, `fix/...`, `refactor/...`); kullanıcı adı yer almaz (`AGENTS.md` kuralı öncelikli) |
| Çatışma çözümü | `dur ve bildir` |
| Refactoring | Her fazda zorunlu planlı `R<n>` refactor noktaları |
| Green denetimi | Etkilenen testler + `rust-check` + `cargo tree -p check-it-core --edges normal` (sıfır dış bağımlılık) + depo kökünde `cargo check --locked`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` |
| Refactor denetimi | `rust-check --class` / `rust-check --since <taban>` (gerekirse `--strict`) + `cargo tree -p check-it-core --edges normal` + tüm workspace testleri ve 4 zorunlu kontrol |
| Belgesiz okuma | Her faz refactor'u sonrası test okunurluğu (`clean-code-test-readability`) |
| Final | `check-it` kendi deposunda koşulmaz; ürün özelliği olarak (`check-it final`) sunulur |
| Mutation testing | `check-it` kendi deposunda koşulmaz; `cargo-mutants` ve PIT adaptörleri üründe yer alır |

## Tamamlanan fazlar

| Faz | Kapsam | Kapanış | Doğrulama |
|---|---|---|---|
| **Faz 1** (`D1`–`D7`, `R1`–`R3`) | 6 crate iskeleti (`check-it-core` sıfır dış bağımlılık), `platform`, `git`, 4 katmanlı YAML/JSON `config` (`os.<aktif_os>` düzleştirme), `rustfmt` / `clippy` / `custom` adaptörleri, CLI (`check`, `run`) ve uyarı günlüğü | `ff574a7` | `75/75` test yeşil; `R3` dogfooding `rust-check` ile uyumlu |
| **Faz 2** (`D8`–`D11`, `R4`) | `google-java-format`, Checkstyle (`main`/`test` + gömülü XML + AST kapsamı), `law-of-demeter`, `--format`, `--max-body <N>` ve ArchUnit tarzı sınır testleri (`architecture_boundaries.rs`) | `661adf5` | `117/117` test yeşil; `R4` (`84a776c`) ve okunurluk (`07ed13a`) |
| **Faz 3** (`D12`–`D15`, `R5`) | `check-it-core` üretim kodunda sıfır değişiklik; `final` (`cargo-mutants`, `error-prone`, `pit`), `doctor [--install] [--all]`, saf Rust akışlı FIPS 180-4 `sha256.rs`, 5 sabit JAR'lı `tool_catalog.rs` ve `curl` + atomik `rename` kurulumu | `a3fa746` | `161/161` test yeşil; `R5` (`5ba27ad`), okunurluk (`41df62c`) ve `rustory-d7-trixie:linux` Docker doğrulaması (`155/155 --offline`) |

## Açık işler

Şu an açık iş yok. (Not: Linux `rustc 1.100.1` derlemesinde görülen `crates/check-it-platform/Cargo.toml:8` satırındaki kullanılmayan `check-it-core` bağımlılık uyarısı isteğe bağlı bir temizlik işidir.)

## Birleştirme ilkeleri

- **Çatışma politikası:** `dur ve bildir` — çakışma oluşursa otomatik karar alınmaz, kullanıcıya raporlanır.
- **Sınır koruması:** `check-it-core` sıfır dış bağımlılık ve dil/OS bağımsızlığı `cargo tree -p check-it-core --edges normal` ve `crates/check-it-core/tests/architecture_boundaries.rs` ile her koşuda doğrulanır.
- **Birleşik doğrulama:** Her birleştirme sonrasında `main` üzerinde 4 `cargo ... --locked` kontrolü ve `rust-check --since <taban>` çalıştırılır.
