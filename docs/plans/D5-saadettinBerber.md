# `D5-saadettinBerber` — `check-it-config`: YAML/JSON ve 4 katman

**Kabul koşulu** YAML/JSON ayrıştırma, katman başına en fazla 1 dosya (`.yaml`/`.yml`/`.json` çakışma reddi), `schema_version = 1`, `#[serde(deny_unknown_fields)]`, `StepKind` (`builtin`/`custom` — `argv`/`shell`), `working_dir` mutlak/`..` kaçış reddi ve 4 katmanlı keşif ile **katman bazında** `os.<aktif_os>` düzleştirmesi birim ve geçici dizin testleriyle doğrulanır.

**Ön koşul** [`R1`](sub-agent/R1.md) tamamlandı.

**Dal / worktree** `feat/config-layers` (sahiplik: yalnız `crates/check-it-config/**`)

**Kapsanan refactor** [`R2`](sub-agent/R2.md)

## Test sınırı

- Şema ayrıştırma, tek-katman doğrulama ve `os.<aktif_os>` düzleştirme: `crates/check-it-config/src/**/tests`.
- 4 katmanlı dosya keşfi ve çakışma testleri: `crates/check-it-config/tests/layer_discovery.rs` (`tempfile` ile izole dizinler). Not: Katmanlar arası `kind` değişim reddi ve `EnvPatch` birleştirme `check-it-core` (`D2-saadettinBerber`) sorumluluğundadır; burada tekrarlanmaz.

## Kısa yolculuklar

### Y1 · YAML/JSON şeması, `schema_version` ve `deny_unknown_fields`
- **Testler:** `parses_valid_yaml_and_json_layers_into_same_config_layer`, `rejects_unknown_fields_and_unsupported_schema_version`, `parses_builtin_and_custom_argv_or_shell_steps_with_env_patch`
- **Red:** Şema DTO'ları ve ayrıştırıcı yok.
- **Green:** `RawLayer` / `RawStep` / `RawFlow` üzerinde `#[serde(deny_unknown_fields)]`, `schema_version = 1`, `builtin` vs `custom` (`argv` / `shell` birbirini dışlar) ve `EnvPatch` (`Set`/`Remove`, YAML `null` → `Remove`) dönüşümü uygulanır.

### Y2 · Tek-katman doğrulama ve dosya çakışma reddi
- **Testler:** `rejects_absolute_and_parent_escaping_working_dir`, `rejects_empty_argv_or_nul_byte_in_step_command`, `rejects_multiple_config_files_in_same_layer`
- **Red:** `working_dir` güvenliği ve aynı katmanda `.yaml`/`.yml`/`.json` çoklu dosya reddi yok.
- **Green:** `ConfigError` varyantlarıyla tek merkezli `validate_layer()` ve katman başına en fazla 1 dosya kuralı eklenir; alt crate `stderr` yazmaz, yalnız tipli `Result` döner.

### Y3 · 4 katmanlı keşif ve katman-bazlı `os.<aktif_os>` düzleştirme
- **Testler:** `discovers_layers_in_global_project_git_dir_local_order`, `flattens_active_os_block_per_layer_without_overriding_higher_layers`
- **Red:** Global (`config.{yaml,yml,json}`), Proje (`.check-it.{yaml,yml,json}`), Worktree git-dir (`<git-dir>/check-it.{yaml,yml,json}`) ve Worktree yerel (`.check-it.local.{yaml,yml,json}`) keşfi ile `TargetOs` düzleştirmesi yok.
- **Green:** `load_layers()` 4 katmanı ve gömülü varsayılan katmanı sırayla döndürür; her katmanın `os.<aktif_os>` bloğu o katman içinde düzleştirilir ve Global `os` bloğu Worktree yerel ayarını ezmez. Diğer OS blokları yine de şema doğrulamasından geçer.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
