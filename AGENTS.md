# check-it

Bu dosya, depo içindeki kalıcı mühendislik yaklaşımını, çalışma sınırlarını ve Rust skill akışını tanımlar.

## Belgeler ve kararlar (`docs/`)

---

**Yeni bir işe başlamadan önce `docs/` altındaki güncel belgeleri kontrol et.**

- Proje kararları, açık işler, mimari ve sorumluluk sınırları, proje sözlüğü ve araştırma notları `docs/` altında tutulur.

- Belgeler arasında çelişki görürsen varsayım yapma; önce kullanıcıyla netleştir.

- Geçici ilerleme bilgilerini, sürüm numaralarını veya makineye özel yolları bu dosyaya değil ilgili belge veya yapılandırma dosyalarına yaz.

## Mimari ve crate yaklaşımı

---

**Sorumlulukları olabildiğince ayrı ve dar kapsamlı Cargo crate'leri olarak ayır.**

- Bu ayrım derleme hızını, bağımsız test edilebilirliği ve paralel worktree çalışmasını korur.

- İş mantığı (akış planlama, diff kapsam filtreleme, bulgu modeli, gruplama, seviye yükseltme, uyarı günlüğü ve çıkış kodu kuralları) harici CLI araçlarından, Git'ten, dosya sisteminden ve işletim sisteminden bağımsız sade Rust çekirdek crate'lerinde yaşar.

- Dış araç adaptörleri (`rustfmt`, Clippy, Checkstyle, `google-java-format`, `law-of-demeter`, Error Prone, PIT, `cargo-mutants` veya özel terminal komutları), Git erişimi, süreç çalıştırma ve CLI kabuğu çekirdeğe dışarıdan bağlanır; bağımlılıklar tek yönde aşağı akar ve çekirdek dış katmanı bilmez.

- Akış, kural ve araç seçimi koda gömülmez; bildirimsel yapılandırma dosyalarından (YAML/JSON) Global → Proje → Worktree katmanlarıyla okunur. Yeni bir dil, araç veya proje/worktree komutu eklemek çekirdek iş mantığını değiştirmemelidir.

- Platform farklarını (Linux, macOS ve Windows yol ayırıcıları, kabuk/süreç çalıştırma, ortam değişkenleri ve geçici dizinler) dar bir platform sınırında izole et.

- Yeni bir crate, trait veya dış bağımlılık eklemeden önce karşılayacağı somut ihtiyacı doğrula.

## Çalışma ve güvenlik sınırları

---

**`check-it` mevcut araçları tek akışta birleştirir; kendi linter veya formatter'ını yazmaz ve hedef projeyi kirletmez.**

- Hedef projenin `Cargo.toml`, `pom.xml` gibi derleme ve yapılandırma dosyalarına dokunma; üretilen ara yapılandırmaları ve günlükleri `target/` veya geçici dizinler altında izole et.

- Kullanıcının açıkça biçimlendirme istediği durumlar (ör. `--format`) dışında hedef projenin kaynak dosyalarını değiştirme.

- Çıktı ve çıkış kodu sözleşmesini tüm dillerde ve özel komut akışlarında tek tip koru: üstte tek satır özet, altında dosya başına gruplanmış yalnızca hatalar; uyarılar zaman damgalı günlük dosyasına yazılır (`--strict` uyarıları terminale yazar ve hata sayar); çıkış kodları `0` temiz veya yalnız uyarı, `1` denetim hatası, `2` araç/ortam/derleme hatasıdır.

- Hedef ortamda eksik bir araç varsa sessizce geçme ya da davranış uydurma; eksik aracı açıkça bildiren bir ortam hatası (`2`) ver.

## Geliştirme kaynakları

---

**Tasarım, uygulama ve inceleme kararlarında ilgili kaynağı kullan; yerel araç (`kb` veya `rust-check`) kurulu değilse bunu eksiklik olarak not et, kural uydurma.**

| Kaynak | Erişim | Ne zaman kullanılır? |
|---|---|---|
| `kb` (`knowledge-bank`) | `kb coding-principles list [count]`, `search "<metin>" [count]`, `show <id> [--full]` (`--json` ve `kb tools` destekler) | İlke bankasını dosya yolu tahmin etmeden sorgulamak gerektiğinde |
| `coding-principles` | `kb` üzerinden `coding-principles` bankası | Mimari, adlandırma, soyutlama, test ve refactoring kararlarını gerekçelendirirken |
| *Effective Rust* | Kitap maddeleri (ör. Item 25–26) ve değişen kodda `rust-check` | Crate sınırları, `feature` seçimi, sahiplik/ödünç alma, hata türü ve API tasarımında |
| `rust-development` | Proje dışındaki rehber (`docs/clean-code.md`, `docs/google-rust.md`, `docs/proje-yapisi.md`) | Örnek desenler, API inceleme tercihleri ve paket sınırı karşılaştırmalarında |

## Rust skill akışı

---

**Değişikliğin bulunduğu adıma göre `clean-skillcraft` içindeki ilgili Rust skill'ini kullan; ayrıntılı uygulama kuralları ilgili skill dosyasındadır.**

| Aşama | Skill | Ne yapar? |
|---|---|---|
| Yönlendirme | `rust-next-step` | Değişikliğin nerede durduğunu ve sırada hangi skill'in olduğunu söyler; önerip durur. |
| Araştırma ve tasarım | `rust-thinking-before-coding` | Kodu, testleri ve proje kaynaklarını inceler; iş mantığını kontrol edip tasarım önerir. |
| Planlama | `rust-planner` | İş sırası, Green denetimleri ve zorunlu `R<n>` refactor noktalarıyla kompakt bir plan hazırlar; onay için durur. |
| Plan inceleme | `rust-plan-review` | Planı bağımsız inceleyicilerle dosya değiştirmeden kaynaklar, worktree, kabul testleri ve refactor açısından denetler. |
| Koordinasyon | `rust-orchestrator` | Onaylı planı seçili worktree ve çatışma kuralına göre doğrulama ve birleştirmeye kadar yönetir. |
| TDD: Red | `rust-developer` | Değişiklik öncesi beklenen başarısızlığı kanıtlayan davranışı ve testi yazar; `test(<kapsam>): ...` ile kaydeder. |
| TDD: Green | `rust-developer` | Onaylı tasarımı uygulayıp testi geçirir; ilgili testler ve `rust-check` birlikte geçmeden `feat`/`fix` commit'i atmaz. |
| TDD: Refactor | `rust-refactoring` | Yeşil testler üzerinde üretim ve test kodunu planlı `R<n>` noktasında birlikte iyileştirir; değişiklik varsa `refactor(<kapsam>): ...` atar. |
| Belgesiz okuma (planlandıysa) | `clean-code-test-readability` | Refactor sonrası planı görmeyen okuyucu gözüyle davranışın test ve koddan anlaşılırlığını kontrol eder. |

- `rust-developer` ardışık işte Red ve Green'i birlikte, paralel düzende ise rol bazlı devirle yürütür. Her yolculuk veya dilim plandaki bir `R<n>` refactor noktasına bağlanır; kapsanmamış ya da bekleyen refactor varken iş kapatılmaz.

- Ortak Clean Code kuralları ve test/refactoring ilkeleri gerektiğinde `clean-code-*` skill'lerinden desteklenir.

## Geliştirme süreci ve Git disiplini

---

**Değişiklikleri küçük, test güdümlü ve kendi başına incelenebilir adımlarla ilerlet.**

- Çekirdek iş mantığını harici araç kurulumu gerektirmeden saf birim testleriyle; Git diff, worktree katmanları ve CLI akışlarını ise geçici yerel git repoları ve sahte (stub) araçlarla doğrula.

- Bağımsız işlerde paralel worktree kullan; dal ve worktree adlarını açık ve konuya özel seç (`feat/...`, `fix/...`, `refactor/...`). Dal veya worktree adlarında kullanıcı adı yer almaz; iş kimlikleri (`D<n>-...`) yalnızca karar ve plan belgelerinde kullanılır. Bu kural, genel skill varsayılanlarına göre önceliklidir.

- Commit mesajlarını Conventional Commits biçiminde tut (en çok 72 karakter, sonda nokta yok).

## Doğrulama

---

**Geliştirme sırasında değişen kodu `rust-check` ile denetle; çıkan hataları ve uyarıları düzeltmeden ilerleme.**

- Geliştirme adımlarında `rust-check` çalıştırarak değişen satırlardaki hataları ve uyarıları hemen gider.

- Refactoring sırasında veya çok adımlı bir TDD sürecinin ardından etkilenen tüm dosyaları görmek için `rust-check --class` veya `rust-check --since <commit>` (gerekirse `--strict`) kullan.

**Her değişiklik sonunda depo kökünde şu dört kontrolün hatasız ve uyarısız geçtiğini doğrula.**

- `cargo check --locked`

- `cargo fmt --all -- --check`

- `cargo clippy --locked --all-targets -- -D warnings`

- `cargo test --locked`
