# check-it mimari ve davranış araştırması

Mevcut `my-setup` betiklerindeki ortak denetim kurallarını sıfır bağımlılıklı tek bir Rust çekirdeğinde (`check-it-core`) toplayıp; dil/araç farklarını adaptörlere, akış ve ortam tercihlerini ise Global → Proje → Worktree katmanlı YAML/JSON yapılandırmasına ayırıyoruz.

## Araştırma planı

| Kaynak | Araştırma sorusu | Sorumlu |
|---|---|---|
| `my-setup` (`origin/main`: `bin/java-check`, `bin/java-final`, `bin/rust-check`, `bin/rust-final`, `rust/clippy.toml`, testler) | Hangi davranışlar dile bağımsız ortak çekirdek sözleşmesi, hangileri araç adaptörüne özgü; hangi `shortcut:` ve kırılganlıklar var? | Mevcut Davranış Analisti |
| `dev-launcher/catalog.toml`, `crates/launcher-catalog`, `kb coding-principles` | YAML/JSON formatı, Global → Proje → Worktree birleştirme, `os` override ve sınır doğrulama kuralları nasıl olmalı? | Yapılandırma ve Katman Analisti |
| `dev-launcher/Cargo.toml`, `docs/architecture.md`, `rust-development/docs/*`, `kb coding-principles` | Sade çekirdek (POJO) ilkesiyle crate bölümü, DAG, trait/port sınırı ve çekirdek türler nasıl kurulmalı? | Çekirdek Mimari Analisti |
| `dev-launcher/crates/launcher-platform`, `launcher-installer`, `launcher-cli/tests`, `my-setup` paralellik/log desenleri | Linux/macOS/Windows farkları, idempotent config/log izolasyonu, paralellik ve taşınabilir test stratejisi nasıl kurulmalı? | Platform, Süreç ve Test Analisti |

## Bulgular

- **Gözlem:** `java-check` ve `rust-check` ortak çekirdek bayraklarını (`--class`, `--since <commit>`, `--strict`), Git diff kapsamını (`HEAD`/`--since` + izlenmeyen dosyalar + saf silmede `(start, start + 1)` komşuları + `+++ b/` sondaki `\t` temizliği), dosya başına gruplanmış hata çıktısını, biçim farklarının dosya başına tek bulguya indirgenmesini, 7 gün budamalı `YYYY-MM-DD_HH-MM-SS-<pid>.log` uyarı günlüğünü ve `0`/`1`/`2` çıkış kodu sözleşmesini paylaşıyor (`my-setup` `origin/main:bin/java-check:13-59,151-178,208-258,296-339,497-506`, `origin/main:bin/rust-check:13-51,84-105,120-170,208-239,272-281`).
- **Gözlem:** `my-setup` gömülü Rust Clippy varsayılanları `rust/clippy.toml` içinde tutuluyor: `too-many-lines-threshold = 4`, `too-many-arguments-threshold = 3`, `max-fn-params-bools = 0`, `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true`, `allow-panic-in-tests = true`, `allow-print-in-tests = true`, `allow-dbg-in-tests = true` (`my-setup` `origin/main:rust/clippy.toml:1-11`).
- **Gözlem:** `my-setup` betiklerinde Windows taşınabilirliğini ve sözleşmeyi kıran sorunlar bulunuyor: POSIX `fork()` + `Storable` (`origin/main:bin/rust-check:172-204`, `origin/main:bin/java-check:260-292`); `java-check` içinde `2` yerine `1` döndürebilen `die` çağrıları (`origin/main:bin/java-check:43-48,182,198,226,587`); `stdout`/`stderr` hata tutarsızlığı (`origin/main:bin/rust-check:67,109`, `origin/main:bin/java-final:45`, `origin/main:bin/rust-final:35`); regex tabanlı `clippy.toml` birleştirme ve XML yaması (`origin/main:bin/rust-check:359-361`, `origin/main:bin/java-check:444-446`); dize içindeki `{`/`}` karakterlerini de sayan `item_end` (`origin/main:bin/rust-check:338-351`); ilk commit öncesi boş repo eksikliği (`origin/main:bin/java-check:295`, `origin/main:bin/rust-check:207`).
- **Gözlem:** `rust-check`, birleştirilmiş `clippy.toml` dosyasını mevcut içerikle aynıysa yeniden yazmıyor; aksi hâlde Cargo tüm workspace'i baştan denetliyor (`origin/main:bin/rust-check:353-371`).
- **Gözlem:** `java-final`, `rust-final` ve `law-of-demeter` çıktıları ortak dosya-gruplu bulgu / uyarı günlüğü / `--strict` sözleşmesine uymuyor (`origin/main:bin/java-check:167-170,569-580`, `origin/main:bin/java-final:208,266-276`, `origin/main:bin/rust-final:104-106`).
- **Gözlem:** `dev-launcher/crates/launcher-catalog`, `schema_version`, köken takibi (`ToolOrigin`), kararlı `id` ve tek merkezli `validate()` desenlerini uyguluyor; ancak `#[serde(deny_unknown_fields)]` ve kısmi alan yaması (partial patch) içermiyor (`dev-launcher/crates/launcher-catalog/src/user_catalog.rs:10-44`, `manifest.rs:69-73,213-269,403-475`).
- **Gözlem:** `dev-launcher/crates/launcher-platform` ve `launcher-installer`; `TargetOs` + `PlatformDirs::for_os_with_overrides` (referans projede `SystemBaseDirs::for_os_with_overrides`), kanonik + sözcüksel normalizasyon (`normalize_lexical`), Windows `.exe`/`.cmd`/`.bat` araması, `augmented_path_env`, `CommandSpec::new` vs `CommandSpec::shell` (`sh -c` / `cmd /C`) ve `HybridRunner` + geçici bare git repo test desenlerini doğrulamış durumda (`launcher-platform/src/paths.rs:14-101`, `discovery.rs:36-43,82-101`, `prereq.rs:8,77-104,137-166`, `launcher-installer/src/runner.rs:22-39,141-188`, `tests/installer_integration.rs:51-180`). Ancak `SystemCommandRunner`, `io::ErrorKind::NotFound` hatasını ayrı varyant olarak ayırmıyor (`runner.rs:159-163`, `error.rs:14-19`).
- **Gözlem:** `kb coding-principles` ilkeleri iş mantığının altyapıdan habersiz sade nesnelerle yazılmasını, altyapının bildirimsel eklenmesini, yeni özelliğin çekirdeği değiştirmeden eklenmesini ve üst katmanın alt ayrıntıları bilmemesini şart koşuyor (`systems/separating-concerns/pojos-and-declarative-infrastructure`, `systems/separating-concerns/factories`, `classes/organizing-for-change/open-closed`, `classes/organizing-for-change/base-knows-no-details`, `names-and-functions/duplication-and-dead-code/encapsulate-boundary-conditions`).
- **Gözlem:** `rust-development` rehberleri önce somut tür/saf fonksiyon kullanmayı, yalnızca somut çokluk veya test sınırı ihtiyacı varsa küçük trait açmayı, iç workspace `enum`'larında kapsamlı `match` için `#[non_exhaustive]` kullanmamayı ve ayrı Cargo crate sınırını derleme/paralellik ihtiyacı doğduğunda kurmayı öneriyor (`docs/clean-code.md:33-59`, `docs/google-rust.md:24-28,45-60`, `docs/proje-yapisi.md:38-44,170-201`).
- **Gözlem:** Yerel Cargo önbelleğinde `serde_yaml_ng-0.10.0.crate` mevcut; gerçek sürüm ve kilit dosyası `D1-saadettinBerber` aşamasında doğrulanıp `Cargo.lock` içine sabitlenecek.
- **Gözlem:** `dev-launcher/Cargo.toml` çalışma alanı düzeni `resolver = "3"`, `edition = "2024"`, `publish = false`, merkezi `[workspace.dependencies]` kullanıyor (`dev-launcher/Cargo.toml:1-43`).
- **Çıkarım:** `check-it-core` hiçbir dış bağımlılık, `serde`, I/O veya trait almadan yalnızca `std` üzerinde kurulmalı; `CommandRunner: Send + Sync` trait sınırı `check-it-platform` içinde tutulmalıdır.
- **Çıkarım:** Paralel yürütme `tokio` yerine `std::thread::scope` ile yapılmalı; süreç-bazlı `Command::env` kullanılmalı (Rust 2024'te `env::set_var` güvensiz), sonuçlar plan sırasıyla toplanmalıdır.
- **Çıkarım:** `os.<aktif_os>` düzleştirmesi `check-it-config` içinde katman bazında yapılmalı; böylece Global içindeki `os` bloğu Worktree ayarını ezmez ve `check-it-core` OS adı bilmez.

## Mevcut kısıtlar

| Kısıt ve kaynak | Bugünkü koruma | Açık kalan yol |
|---|---|---|
| Çekirdek dış bağımlılıktan bağımsız kalır (`AGENTS.md`, `kb: pojos-and-declarative-infrastructure`) | Yeni depo; henüz kod yok | `cargo tree -p check-it-core --edges normal` ile otomatik doğrulanmalı |
| Hedef proje kirletilmez (`AGENTS.md`) | `my-setup`'ta `target/` veya geçici dizin | Boş veya `target_directory` olmayan projelerde `<git-dir>` ve sistem temp yedeği gerekir |
| Çıkış kodları `0`/`1`/`2` ve eksik araçta sessiz geçmeme (`AGENTS.md`) | `my-setup`'ta `die` (`1` dönebilir) ve `SystemCommandRunner`'da `NotFound` ayrışmaması | `SpawnNotFound` → `2` (Windows `shell` modunda `requires` önkontrolü dahil) ve `stderr` zorlaması `platform`/`cli` sınırında kurulmalı |
| Bilinmeyen alan, yol kaçışı ve sürüm reddi (`launcher-catalog` bulgusu) | `launcher-catalog`'da `deny_unknown_fields` eksik | Tüm config şema tiplerinde `#[serde(deny_unknown_fields)]`, `schema_version = 1`, mutlak/`..` `working_dir` reddi ve katman başına en fazla 1 dosya kuralı uygulanmalı |

## Mantık tutarlılığı

| Kural | Karar veren | Uygulayan ya da tekrar eden | Tutarlı mı? |
|---|---|---|---|
| Ortam hatasında çıkış kodu `2` | `AGENTS.md` | `java-check` (`die` ile `1`), `rust-check` (`stop` ile `2`), `rust-final` (`2`) | Hayır: `java-check` bazı ortam hatalarında `1` döndürebiliyor |
| Hata mesajı akışı (`stderr`) | `AGENTS.md` / CLI sözleşmesi | `rust-check:67` (`stdout`), `rust-check:109` (`stderr`), `java-final:45` (`stdout`) | Hayır: `check-it-cli` tüm ortam hatalarını yalnız `stderr`'e yazmalı |
| Uyarı günlüğü ve `--strict` | `java-check` / `rust-check` | `java-final` / `rust-final` / `law-of-demeter` | Hayır: `final` ve LoD ortak rapor/log akışına girmemiş |
| Git diff `--relative` kullanımı | `rust-check:208,220` | `java-check:296,331` (`--relative` yok) | Hayır: `check-it-git` tek yerden normalize edilmiş göreli yol üretmeli |

## Değişen türler

Yeni proje olduğu için önerilen `check-it-core` türleri [architecture.md](../architecture.md#çekirdek-alan-türleri-check-it-core) tablosunda özetlenmiştir. Her tür tek bir sorumluluğa odaklanır; hiçbir tür I/O veya dış araç bağımlılığı taşımaz.

## Kapanan tasarım kararları

- **Worktree yapılandırma konumu (kullanıcı kararı, 20 Aralık 2026):** Hem `<git-dir>/check-it.yaml` hem `<worktree>/.check-it.local.yaml` desteklenecek; öncelik sırası `Proje → Worktree git-dir → Worktree yerel`.
- **Akış modeli (kullanıcı kararı, 20 Aralık 2026):** Yapılandırma `steps` (`builtin` / `custom` — `argv` veya `shell`) + `flows` (`parallel` / `serial`) modelini kullanacak.
- **`--format` bayrağı (20 Aralık 2026):** Faz 2'ye bırakıldı; Faz 1 hedef kaynak dosyalarına dokunmayan salt okunur denetimle başlar.
- **`Final` ve `Mutation testing` (kullanıcı kararı, 20 Aralık 2026):** Faz 1'de `rust-final` / mutasyon testi uygulanmayacak.
- **İkili adı ve `os.<aktif_os>` yerleşimi (plan incelemesi, 20 Aralık 2026):** İkili adı `[[bin]] name = "check-it"`; `os.<aktif_os>` `check-it-config` içinde katman bazında düzleştirilir.

## Tasarım önerisi

- **Seçilen:** 6 dar Cargo crate'i (`check-it-core`, `check-it-platform`, `check-it-git`, `check-it-config`, `check-it-adapters`, `check-it-cli`); YAML birincil + JSON ikincil şema; `std::thread::scope` paralellik; 3 fazlı geliştirme (Faz 1: Çekirdek + Rust + `custom` komutlar; Faz 2: Java + `--format`; Faz 3: `final` + `doctor`).
- **Seçilmeyen:** `tokio` async runtime (bloklayan alt süreç orkestrasyonunda gereksiz ağırlık); TOML birincil format (`AGENTS.md` YAML/JSON belirtiyor ve iç içe katman/OS override'ları YAML'da daha okunaklı); `check-it-core` içinde `serde`, OS adı veya geniş port trait'leri.
- **Bedel:** 6 crate başlangıçta tek crate'e göre daha fazla `Cargo.toml` ve sınır eşlemesi gerektirir; buna karşılık derleme hızı, bağımsız test edilebilirlik ve paralel worktree çalışmasını korur.
- **Kabul ölçütü:** Faz 1 tamamlandığında `check-it` kendi Rust deposunda `rustfmt`, `clippy` ve örnek `custom` adımı çalıştırır; `--class`, `--since`, `--strict`, uyarı günlüğü (7 gün budama) ve `0`/`1`/`2` çıkış kodlarını sağlar; 4 katmanlı yapılandırma ve OS override geçici git worktree testleriyle doğrulanır; hedef projenin `Cargo.toml` ve `git status` durumu kirlenmez.
