# check-it mimarisi

**20 Aralık 2026** · Onaylanan mimari kararlar, gerekçeler, crate sınırları, yürütme yaşam döngüsü ve geliştirme fazları. İlgili belgeler: [decision.md](decision.md), [DICTIONARY.md](DICTIONARY.md) ve [research.md](plans/research.md).

## 1. Amaç ve Kapsam

---

**`check-it`, var olan kod denetim araçlarını ve projeye veya worktree'ye özgü terminal komutlarını tek bir bildirimsel akışta birleştiren, Linux, macOS ve Windows'ta aynı davranan Rust CLI orkestratörüdür.**

- **Kapsam içi:** Değişiklik odaklı kapsam (diff-first), Global → Proje → Worktree katmanlı YAML/JSON yapılandırma, `steps` + `flows` akış modeli, paralel adım yürütme, dosya başına gruplanmış tek tip çıktı ve 7 günlük uyarı günlüğü, sabit çıkış kodu sözleşmesi (`0`/`1`/`2`), Faz 2 Java araçları (ve `--format`) ile Faz 3 `final` / `doctor` akışları.

- **Kapsam dışı:** Kendi linter, formatter veya mutasyon testi motorunu yazmak; hedef projenin `Cargo.toml`, `pom.xml` gibi derleme/yapılandırma dosyalarına dokunmak; genel amaçlı CI sunucusu veya paket yöneticisi olmak.

## 2. Alınan Mimari Kararlar ve Gerekçeleri

---

**Her karar, iş mantığını dış araçlardan ve işletim sisteminden ayırmak, farklı ortamlarda aynı sonucu vermek ve hedef projeyi kirletmemek için seçildi.**

| Konu | Seçilen karar | Gerekçe |
|---|---|---|
| Dil ve çalışma ortamı | Rust (`edition = "2024"`, `resolver = "3"`); ikili adı `[[bin]] name = "check-it"` | Linux, macOS ve Windows'ta tek native çalıştırılabilir dosya üretir; hedef makinede Perl, Python veya JVM aramaz. |
| Çekirdek tasarımı | Sade çekirdek (`check-it-core`: yalnız `std`, sıfır I/O, sıfır trait, sıfır `serde`) | `coding-principles` (`pojos-and-declarative-infrastructure`, `open-closed`, `base-knows-no-details`) uyarınca çekirdek dil, araç ve işletim sistemi adı bilmez; `cargo tree -p check-it-core --edges normal` ile sıfır bağımlılık doğrulanır. |
| Yapılandırma formatı | Birincil YAML (`serde_yaml_ng`), aynı şemayla ikincil JSON (`serde_json`) | YAML yorum ve iç içe katman/OS tanımlarında okunaklıdır; JSON makine üretimi için belirsizlik içermez. Aynı katmanda `.yaml`, `.yml` ve `.json` dosyalarından en fazla **1** dosya bulunabilir; birden fazlası çıkış kodu `2` çakışma hatasıdır. Tüm şema tiplerinde `#[serde(deny_unknown_fields)]` ve `schema_version = 1` zorunludur. |
| Katmanlama ve worktree desteği | `Gömülü → Global (+ Global.os) → Proje (+ Proje.os) → Worktree git-dir (+ git-dir.os) → Worktree yerel (+ yerel.os) → CLI bayrakları` | `check-it-config`, `os.<aktif_os>` bloğunu `check-it-platform::TargetOs` üzerinden **katman bazında** düzleştirir; böylece Global içindeki bir `os` bloğu Worktree ayarını ezmez ve çekirdek OS adı bilmez. Hem `.gitignore` gerektirmeyen `<git-dir>/check-it.yaml` hem görünür `<worktree>/.check-it.local.yaml` desteklenir. |
| Akış modeli | `steps` (`builtin` / `custom`) + `flows` (`check`, `final`, özel akışlar; `parallel` / `serial`) | Kararlı kimlikli adımlar akışlardan ayrılır. Özel adımlar `kind: custom` ile tanımlanır ve yürütme kipi olarak doğrudan `argv: [...]` veya kabuk `shell: "..."` (`sh -c` / `cmd /C`) taşır. Katmanlar arası `kind` değişim reddi ve `EnvPatch` (`Set`/`Remove`) birleştirme kuralları `check-it-core` içindedir. |
| `--format` ve `--max-body` kapsamı (Faz 2) | `--format` (`FormatMode::CheckOnly` / `Apply`) ve `--max-body <N>` (`NonZeroUsize`) | `--format` önce değişen satırları biçimlendirir (`rustfmt` veya `google-java-format`), ardından `DiffScope` yeniden hesaplanıp denetim koşulur. `--max-body <N>` yalnız üretim Java kodunda Checkstyle `statementCountError` üst sınırını doğrudan `N` yapar (`java-check` ile birebir). |
| Java araçları ve JAR keşfi (Faz 2) | Saf Rust satır farkı + Checkstyle `-t` AST + gömülü XML | POSIX `diff` veya `javac` ile derlenen `JavaCheckHelper` gerektirmez; Linux, macOS ve Windows'ta doğrudan çalışır. Gömülü `checkstyle.xml` / `checkstyle-test.xml` atomik ve idempotent yazılır. JAR arama sırası: adım `env` (`CHECKSTYLE_JAR` / `GOOGLE_JAVA_FORMAT_JAR`) → `<data_dir>/check-it/<jar>` → `~/.local/share/java-check/<jar>`; eksik JAR ortam hatası (`2`) verir. |
| Varsayılan `check` akışı seçimi (Faz 2) | `check-it-config` içinde Embedded katmanında proje belirteci algılama | Yalnız Embedded katmanında (`layers[0]`) belirlenir; Global/Proje/Worktree `flows.check` her zaman kazanır. `pom.xml`/`build.gradle`/`build.gradle.kts`/`src/main/java` varsa (ve `Cargo.toml` yoksa) `java-check`, aksi hâlde `rust-check` seçilir; `check-it-core` dil adı bilmez. |
| `law-of-demeter` çıktısı (Faz 2) | Ortak `Finding` modeline ayrıştırma | `<path>:<line>  <method>  <call>  Violation: <msg>` satırları `Severity::Error` (`rule: "law-of-demeter"`) olarak dosya başına gruplanır. |
| `final` akışları (Faz 3) | `rust-final` (`cargo-mutants`) ve `java-final` (`pit` → `error-prone`); `check-it-core` üretim kodunda sıfır değişiklik | `final [base-branch]` komutu `GitInspector::resolve_base_branch` ile taban SHA'yı çözer (`ScopeMode::WholeFile`, `AdapterContext::diff_base`); `check-it-adapters` rank-2'de `check-it-git`'e bağımlı olmaz. Taban test/derleme/araç hatası → `stderr` + `2` ve izole günlük; Error Prone `[ERROR]` → `1`; uyarılar/hayatta kalan mutantlar/`NO_COVERAGE`/testsiz modül → `Severity::Warning` (varsayılanda `0`, `--strict` ile `1`). `std::env::join_paths`, saf Rust unified diff ve XML entity çözümlemesiyle üç OS'te aynı çalışır. |
| `doctor` ve otomatik JAR kurulumu (Faz 3) | `check-it doctor [--install] [--all]` + saf Rust akışlı SHA-256 + `CommandRunner` üzerinden `curl` | Yeni dış crate eklemeden 5 sabit JAR (`tool_catalog.rs`, `my-setup` `origin/main:install` SHA-256 özetleri) doğrulanır. `--install` eksik/bozuk `data_dir` JAR'ını aynı dosya sistemindeki `.part` dosyasına (`curl -fsSL --proto '=https' --tlsv1.2`) indirir, akışlı SHA-256 doğrular (uyuşmazlıkta RAII ile siler) ve atomik `rename` ile `data_dir` içine kurar; bozuk `step_env` override'ı açık hata verir. Sağlıklı `stdout` + `0`; eksik/bozuk/indirme hatasında `stdout` durum raporu + `stderr` kısa hata özeti + `2`; yapılandırma hatasında yalnız `stderr` + `2`. |
| Linux Docker doğrulaması (Faz 3) | Yerel `rustory-d7-trixie:linux` görüntüsünde salt okunur bağlama + `/tmp/work` kopyası | Host macOS `target/` dizini ve git ağacı kirletilmeden `cargo test --locked`, `check-it check --since 661adf5`, `check-it doctor [--install]` ve `check-it final` gerçek Linux üzerinde doğrulanır. |
| Paralellik | `std::thread::scope` ve `CommandRunner: Send + Sync` | `tokio` gibi bir async runtime bağımlılığı olmadan üç işletim sisteminde çalışır. Alt süreçlere ortam değişkenleri süreç-bazlı `Command::env` ile verilir (Rust 2024'te güvensiz `std::env::set_var` kullanılmaz). Çıktılar plan sırasıyla toplanır; işçi thread panikleri yakalanıp `EnvironmentError` (`2`) olarak döner. |
| Projeyi kirletmeme | Ara yapılandırmalar `<target_directory>/check-it/` altında idempotent + benzersiz geçici dosya ve atomik `rename`; günlükler `<target_directory>/check-it-warnings/` | `CARGO_TARGET_DIR` dikkate alınır; `target_directory` yoksa yedek sırası `<git-dir>/check-it/` → `temp_dir()/check-it/` (günlüklerde `<git-dir>/check-it-warnings/` → `temp_dir()/check-it-warnings/`). İçeriği değişmeyen `clippy.toml` yeniden yazılmaz; değişiklikte aynı dizinde `clippy.toml.<pid>.<seq>.tmp` oluşturulup atomik `rename` yapılır. |
| Uyarı günlüğü ve `--strict` | Varsayılanda zaman damgalı günlük; `--strict` altında günlük **yazılmaz** | 7 günden eski günlük dosyaları her çalıştırmada budanır. `--strict` uyarıları `stdout`'a yazar, günlük dosyası oluşturmaz ve çıkış kodunu `1` yapar. Günlük I/O hatası `stderr` + `2` üretir. |
| Çıkış kodu ve akış ayrımı | `0` temiz/yalnız uyarı, `1` denetim hatası (veya `--strict` ile uyarı), `2` araç/ortam/derleme/yapılandırma hatası | Özet, dosya başına gruplu hatalar ve `--strict` uyarıları yalnız `stdout`'a; yapılandırma, önkoşul, Git, araç ve I/O hataları yalnız `stderr`'e (`check-it-cli` sınırında) yazılır. Doğrudan `argv` çağrısında `ErrorKind::NotFound` → `SpawnNotFound` (`2`); sinyal kesintisi (`code() == None`) → `TerminatedBySignal` (`2`). Windows `shell` (`cmd /C`) eksik komutta `cmd.exe` bulduğu için önkoşul `requires` kontrolü şarttır. |

### İşletim sistemine göre varsayılan dizinler

| İşletim sistemi | Global yapılandırma (`config.yaml` / `.yml` / `.json`) | Geçici/günlük yedeği (hedef dışı) |
|---|---|---|
| **macOS** | `~/Library/Application Support/check-it/` | `$TMPDIR/check-it-warnings/` |
| **Linux** | `${XDG_CONFIG_HOME:-~/.config}/check-it/` | `/tmp/check-it-warnings/` |
| **Windows** | `%APPDATA%\check-it\` | `%TEMP%\check-it-warnings\` |

## 3. Workspace ve Crate Sınırları

---

**Bağımlılıklar tek yönde aşağı akar; `check-it-core` hiçbir dış crate'e ve hiçbir dış katmana bağımlı değildir.**

```text
                       check-it-cli (bin: check-it, clap, çıktı/günlük I/O, ExitCode)
                       /        |          \               \
                      /         |           \               \
     check-it-adapters    check-it-config    check-it-git    check-it-platform
    (rustfmt, clippy,    (YAML/JSON okuma,  (git diff,      (OS yol, PATH, kabuk,
     custom argv/shell;   şema doğrulama,    merge-base,     PlatformDirs,
     std::thread::scope)  katman+os düz.)    worktree)       CommandRunner: Send+Sync)
          |      \          |       |          /      |          /
          |       +---------+-------+---------+       |         /
          |                 |       |                 |        /
          |                 |       +--------+--------+       /
          |                 |                v               /
          |                 |        check-it-platform  <---+
          |                 |                |
          +-----------------+----------------+
                            v
                      check-it-core
         (saf Rust: yalnız std — sıfır I/O, sıfır dış bağımlılık)
```

- **`crates/check-it-core`:** Katman birleştirme kuralları (`kind` değişim reddi, `EnvPatch`), akış planlama (`diff_scoped` dahil), diff kapsam filtreleme, bulgu modeli, açık kural çifti tabanlı gölgeleme/tekilleştirme, biçim farkı indirgeme, dosya başına gruplama, `--strict` yükseltme, uyarı günlüğü biçimleme, 7 günlük budama planı ve çıkış kodu (`0`/`1`/`2`) kurallarını taşır.

- **`crates/check-it-platform`:** Linux/macOS/Windows yol normalizasyonu (`/` ayırıcı, Windows `\\?\` önek temizliği, kanonik/sözcüksel fallback), `TargetOs` + `PlatformDirs::for_os_with_overrides`, `PATH` zenginleştirme ve `.exe`/`.cmd`/`.bat` keşfi, `CommandRunner: Send + Sync` trait'i ve `SystemCommandRunner` (`Command::env`, `SpawnNotFound`, `TerminatedBySignal`) sınırını izole eder.

- **`crates/check-it-git`:** Yerel Git deposu/worktree kökü, `git diff -U0 --relative`, izlenmeyen dosyalar, saf silmede komşu satır kuralı, `+++ b/` sondaki `\t` temizliği, `merge-base`, boş repo (ilk commit öncesi unborn `HEAD` → tüm izlenmeyen dosyalar yeni kabul edilir), geçersiz `--since` ve git dışı dizin hatalarını tipli `Result` olarak `DiffScope`'a çevirir.

- **`crates/check-it-config`:** Global, Proje, Worktree git-dir ve Worktree yerel katmanlarını `.yaml`/`.yml`/`.json` olarak okur; katman başına en fazla 1 dosya kuralını, `schema_version = 1`, `#[serde(deny_unknown_fields)]`, `working_dir` mutlak yol/`..` kaçış reddini ve katman bazında `os.<aktif_os>` düzleştirmesini (`TargetOs`) uygulayıp OS'siz `check-it-core::ConfigLayer` değerlerine çevirir.

- **`crates/check-it-adapters`:** Yerleşik araç adaptörlerini (`rustfmt`, `clippy` JSON + gömülü varsayılanlarla idempotent/atomik `clippy.toml` birleştirme) ve `custom` (`argv` / `shell`) adaptörlerini yürütür; `std::thread::scope` ile paralel grupları plan sırasıyla çalıştırır ve panikleri `EnvironmentError` (`2`) olarak yakalar. Faz 2 (Java ve `--format`) ile Faz 3 (`cargo-mutants`, Error Prone, PIT) çekirdeğe dokunmadan yeni adaptör modülleri olarak eklenir.

- **`crates/check-it-cli`:** `[[bin]] name = "check-it"` üreten birleştirme kökü; `clap` ile `check` (`--class`, `--since`, `--strict`) ve `run <akış>` alt komutlarını sunar, adım+katman bağlamlı hata mesajlarını yalnız `stderr`'e, rapor/özet/`--strict` uyarılarını yalnız `stdout`'a yazar, uyarı günlüğünü diske yazar/budar ve `ExitCode` (`0`/`1`/`2`) döndürür.

### Çekirdek alan türleri (`check-it-core`)

Workspace içi crate'lerde (`publish = false`) derleyicinin kapsamlı `match` kontrolünü korumak için iç `enum`'larda `#[non_exhaustive]` kullanılmaz.

| Tür | Tek sorumluluğu |
|---|---|
| `ConfigLayer` / `EffectiveConfig` | OS'ten arındırılmış tek katman kısmi yapılandırmasını ve birleştirilmiş son yapılandırmayı taşır. |
| `StepKind` / `EnvPatch` | Adım yürütme biçimini (`Builtin`, `Argv(Vec<String>)`, `Shell(String)`) ve ortam değişkeni yamasını (`Set(String)`, `Remove`) geçersiz durum üretmeden modeller. |
| `StepSpec` / `FlowSpec` | Kararlı kimlikli tek bir adımı ve `parallel`/`serial` gruplu adlandırılmış akışı (`diff_scoped` bayrağı dahil) tanımlar. |
| `ExecutionPlan` / `PlanStep` | Seçilen akış ve CLI bayraklarına göre çalışacak adım sırasını, kapsamını ve paralellik gruplarını taşır. |
| `LineRange` / `Location` | Doğrulayıcı kurucularla `start >= 1 && start <= end` satır aralığını ve normalize edilmiş göreli `/` dosya yolunu garanti eder. |
| `DiffScope` | Değişen dosyaları `LineRange` listelerine eşleyerek bulguları kapsama göre süzer. |
| `Finding` / `Severity` | Araç çıktısından ayrıştırılan tek bulguyu (`Error`/`Warning`, araç, kural, `Location`, mesaj) ortak şemada toplar. |
| `ToolOutcome` | Tek adımın sonucunu açık biçimde ayırır: bulgu listesi veya araç/ortam/derleme hatası (`2`). |
| `Report` / `FileGroup` | Özet sayaçlarını, dosya başına sıralı hata gruplarını, uyarı özetini ve günlüğe gidecek uyarı listesini üretir. |
| `ExitOutcome` | Sözleşmeli çıkış kodunu (`Clean = 0`, `CheckFailure = 1`, `EnvironmentError = 2`) bildirir. |
| `WarningLogEntry` / `PrunePlan` | Zaman damgası/`pid`/`seq` parametreleriyle günlük dosya adı ve içeriğini biçimlemeyi (`WarningLogEntry`), 7 günden eski silinecek dosya adlarını seçmekten (`PrunePlan`) ayırır. |

## 4. Yürütme Yaşam Döngüsü

---

**Alt crate'ler yalnız tipli `Result` veya `ToolOutcome` döner; `stdout`/`stderr` yazımı ve `ExitCode` kararı yalnız `check-it-cli` katmanındadır.**

1. **Katman keşfi, tek-katman doğrulama ve OS düzleştirme (`check-it-config`):** Gömülü varsayılanlara ek olarak Global, Proje, Worktree git-dir ve Worktree yerel dosyalarını bulur; aynı katmanda birden fazla dosya varsa veya şema/yol güvenliği ihlali varsa tipli hata döner. Her katman içinde `os.<aktif_os>` bloğunu `TargetOs` ile düzleştirip OS'siz `ConfigLayer` listesi üretir.
2. **Birleştirme ve plan üretimi (`check-it-core`):** Katmanları öncelik sırasıyla birleştirir (`kind` değişimi reddedilir, `EnvPatch` uygulanır), CLI bayraklarını (`--class`, `--since`, `--strict`) uygular ve akışın `diff_scoped` olup olmadığını içeren `ExecutionPlan`'ı üretir.
3. **Önkoşul kontrolü (`check-it-platform`):** Etkin (`enabled: true`) adımların `requires` listesindeki yürütülebilirleri kontrol eder. Eksik araç varsa `check-it-cli`, hangi adım ve katmanın istediğini ekleyerek `stderr`'e yazar ve `2` ile çıkar.
4. **Git diff kapsamı (`check-it-git`):** Yalnız `ExecutionPlan` diff-kapsamlıysa çalışır. `HEAD` veya `--since <commit>` farkını, izlenmeyen dosyaları ve saf silme komşu satırlarını `DiffScope` olarak üretir (boş repoda unborn `HEAD` altında izlenmeyen dosyalar yeni sayılır; geçersiz `--since` veya git dışı dizin tipli hata → `stderr` + `2`). Değişiklik yoksa `stdout`'a kısa özet yazıp `0` döner.
5. **Paralel yürütme (`check-it-adapters`):** Paralel grupları `std::thread::scope` ile çalıştırır ve sonuçları plan sırasıyla `ToolOutcome` olarak toplar (`rustfmt` / `clippy` / `custom` çıkış kodu, sinyal kesintisi ve işçi panik dönüşümleri dahil).
6. **Raporlama ve çıkış kararı (`check-it-core`):** Herhangi bir adımda araç/ortam/derleme hatası varsa `ExitOutcome::EnvironmentError` (`2`) üretilir. Aksi hâlde bulgular kapsama göre süzülür, tekilleştirilir, açık kural çiftiyle gölgelenir, biçim farkları dosya başına indirgenir, `--strict` yükseltmesi uygulanır ve `Report` + `ExitOutcome` döner.
7. **Günlük ve terminal çıktısı (`check-it-cli`):** Ortam/araç/yapılandırma hataları yalnız `stderr`'e yazılıp `2` döndürülür. Normal raporlama `stdout`'a yazılır (üstte tek satır özet, altında dosya başına gruplanmış hatalar veya `--strict` ile uyarılar da); her çalıştırmada 7 günden eski günlükler budanır, `--strict` yoksa uyarılar zaman damgalı günlük dosyasına kaydedilir ve `ExitCode` döndürülür.

## 5. Geliştirme Fazları

---

| Faz | Kapsam | Kanıtladığı varsayım |
|---|---|---|
| **Faz 1** | Çekirdek + `platform` + `git` + `config` + Rust (`rustfmt`, `clippy`) + `custom` (`argv`/`shell`) + CLI (`check`, `run`) | Çekirdek akış ve katmanlı YAML/JSON modeli çalışıyor; `check-it` kendi Rust deposunu kaynak dosyaya dokunmadan denetleyebiliyor. |
| **Faz 2** | Java adaptörleri (`google-java-format`, Checkstyle üretim/test kuralları + metot kapsamı, `law-of-demeter`), `--format` ve `--max-body <N>` | `check-it-core` dil adı bilmeden bambaşka bir dil, araç ailesi ve biçimlendirme kipi aynı akışa bağlanabiliyor. |
| **Faz 3** | Bitiş akışları (`final`: `cargo-mutants`, Error Prone, PIT) ve ortam kontrolü (`doctor`, SHA-256 doğrulamalı araç kurulumu) | Geliştirme döngüsünün tamamı yeni bir makinede bile tek araçtan yönetilebiliyor. |

Aktif işler, kabul koşulları, kısa iş planları ve çalışma sırası [decision.md](decision.md) dosyasındadır.
