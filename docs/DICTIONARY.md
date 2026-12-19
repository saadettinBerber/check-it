# check-it sözlüğü

Projeye özgü terimlerin kalıcı anlamları.

| Terim | Anlamı |
|---|---|
| **Çekirdek (`check-it-core`)** | Git, süreç çalıştırma, dosya sistemi, işletim sistemi ve serileştirmeden bağımsız; yalnızca `std` kullanan saf Rust iş mantığı crate'i. |
| **Adaptör** | Harici bir CLI aracını (`rustfmt`, Clippy, Checkstyle, `custom` komut vb.) çalıştırıp çıktısını ortak `Finding` modeline çeviren dış sınır modülü (`check-it-adapters`). |
| **Adım (`Step`)** | Yapılandırmada kararlı bir kimlikle tanımlanan, `builtin` (adaptör kayıtlı) veya `custom` (`argv` doğrudan çağrı ya da `shell` kabuk kipi) türündeki tek denetim ya da yürütme birimi. |
| **Akış (`Flow`)** | Adımların hangi sırayla (`serial`) veya eşzamanlı olarak (`parallel`) çalışacağını ve diff-kapsamlı olup olmadığını tanımlayan adlandırılmış yürütme tanımı (`check`, `final` veya özel akış). |
| **Katman (`Layer`)** | Yapılandırmanın öncelik sırasına göre okunduğu kaynaklardan biri: Gömülü varsayılan, Global (`config.yaml` / `.yml` / `.json`), Proje (`.check-it.yaml`), Worktree git-dir (`<git-dir>/check-it.yaml`), Worktree yerel (`.check-it.local.yaml`) ve CLI bayrakları. Her katman kendi içinde `os.<aktif_os>` bloğunu `check-it-config` aşamasında düzleştirir. |
| **Diff kapsamı (`DiffScope`)** | `HEAD` veya `--since <commit>` farkından (izlenmeyen dosyalar, boş repo unborn `HEAD` durumu ve saf silmenin iki komşu satırı dahil) üretilen, göreli `/` yollarından doğrulanmış satır aralıklarına eşlenen kapsam modeli. |
| **Bulgu (`Finding`)** | Herhangi bir araç çıktısından ayrıştırılmış tek denetim kaydı: araç kimliği, kural adı, seviye (`Error`/`Warning`), normalize edilmiş göreli `Location` ve kısa mesaj. |
| **Gölgeleme (`Shadowing`)** | Aynı dosya ve satırda açık olarak tanımlanmış bir gölgeleme kural çiftine giren daha ağır hata bulgusu varsa eşleşen daha hafif uyarının çıktıdan bastırılması kuralı; ilgisiz araç bulgularını bastırmaz. |
| **Uyarı günlüğü (`Warning Log`)** | Varsayılan kipte terminali doldurmaması için uyarıların yazıldığı, 7 günden eski kayıtları her çalıştırmada budanan zaman damgalı günlük dosyası (`--strict` altında yazılmaz). |
| **Katı kip (`--strict`)** | Uyarıları `stdout`'a yazdıran, uyarı günlüğü dosyası oluşturmayan ve herhangi bir uyarı bulunduğunda çıkış kodunu `1` yapan çalışma kipi. |
| **Çıkış kodu sözleşmesi** | Tüm diller ve özel komut akışlarında sabit çıkış anlamları: `0` temiz veya yalnız uyarı, `1` denetim hatası (veya `--strict` ile uyarı), `2` araç, ortam, derleme veya yapılandırma hatası (`stderr`). |
| **Idempotent yapılandırma yazımı** | Üretilen ara araç yapılandırmasının (ör. birleştirilmiş `clippy.toml`) mevcut içerikle birebir aynıysa diske yeniden yazılmaması; değişiklik varsa aynı dizinde benzersiz geçici dosya ve atomik `rename` ile güncellenmesi. |
