# `D10-saadettinBerber` — Java analiz adaptörleri (`java_ast`, `checkstyle`, `law-of-demeter`)

**Kabul koşulu** Checkstyle `-t` AST ayrıştırma (`MethodRange` ve `pkg.Class#method` hedefleri), gömülü `checkstyle.xml`/`checkstyle-test.xml` + `--max-body <N>` + opsiyonel `java-check-suppressions.xml` + metot/sınıf-satırı kapsam filtresi ve `law-of-demeter` (Maven yoksa veya değişen main metodu yoksa atlama, `target/classpath.txt` hazırlama, `Violation:` ayrıştırma) sahte `CommandRunner` testleriyle doğrulanır.

**Ön koşul** `D8-saadettinBerber` `main` üzerinde doğrulandı.

**Dal / worktree** `feat/java-analysis-adapters` (sahiplik: yalnız `crates/check-it-adapters/src/{java_ast,checkstyle,law_of_demeter}.rs`, `crates/check-it-adapters/assets/{checkstyle,checkstyle-test}.xml` ve `crates/check-it-adapters/tests/{java_ast,checkstyle_adapter,law_of_demeter_adapter}.rs`)

**Kapsanan refactor** [`R4`](sub-agent/R4.md)

## Test sınırı

Sahte (`Send + Sync`) `CommandRunner` ve sabit fixture çıktılarıyla gerçek JDK/Maven/`law-of-demeter` kurulumu olmadan doğrulanır.

## Kısa yolculuklar

### Y1 · Checkstyle `-t` AST ayrıştırma (`java_ast`)
- **Testler:** `parses_nested_methods_ctors_and_record_headers_from_checkstyle_ast`, `maps_diff_lines_to_changed_methods_and_lod_targets`
- **Red:** `java_ast` boş stub; `MethodRange` ve `pkg.Class#method` hedef üretimi yok.
- **Green:** Checkstyle `-t` çıktısı ayrıştırılır (`CLASS_DEF`/`RECORD_DEF`/`METHOD_DEF`/`CTOR_DEF`/`COMPACT_CTOR_DEF`/`RECORD_COMPONENTS`); dokunulan diff satırlarına göre değişen metotlar ve `pkg.Class#method` (veya `--class` altında `pkg.Class`) hedefleri döndürülür.

### Y2 · `checkstyle` adaptörü (üretim/test ayrımı ve `--max-body`)
- **Testler:** `splits_main_and_test_sources_with_embedded_configs_and_max_body`, `filters_checkstyle_findings_to_changed_methods_and_class_line_rules`, `returns_environment_error_when_checkstyle_fails_without_errors`
- **Red:** `checkstyle.xml`/`checkstyle-test.xml` gömülü değil ve `run_checkstyle` boş stub.
- **Green:** `my-setup` `origin/main` altındaki `checkstyle.xml` ve `checkstyle-test.xml` `assets/` içine alınıp `include_str!` ile gömülür; `write_file_idempotent_atomic` ile yazılır; `--max-body <N>` yalnız üretim config'indeki `statementCountError` üst sınırını günceller; `[ERROR|WARN] <file>:<line>[:<col>]: <msg> [<rule>]` ayrıştırılıp metot aralığı ve sınıf-satırı kurallarıyla (`classSize`, `lombokConstructor`, `sharedTestState`, `fixedTestOrder`) süzülür.

### Y3 · `law-of-demeter` adaptörü
- **Testler:** `skips_lod_when_not_maven_or_no_changed_main_methods`, `prepares_classpath_once_when_missing_and_parses_violations`, `returns_environment_error_when_lod_or_mvn_fails`
- **Red:** `run_law_of_demeter` boş stub; Maven/classpath kontrolü ve `Violation:` ayrıştırıcısı yok.
- **Green:** `pom.xml` yoksa veya değişen main hedefi yoksa `0` bulgu döner; `target/classpath.txt` yoksa `mvn -q test-compile dependency:build-classpath -Dmdep.outputFile=target/classpath.txt` çalıştırılır; `law-of-demeter --only <hedef>...` çıktısındaki `<path>:<line>  <method>  <call>  Violation: <msg>` satırları `Finding` (`Severity::Error`, `rule: "law-of-demeter"`) olarak ayrıştırılır.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
