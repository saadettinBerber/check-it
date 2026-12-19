# `D3-saadettinBerber` — `check-it-platform`: platform sınırı

**Kabul koşulu** Yol normalizasyonu, `TargetOs` + `PlatformDirs::for_os_with_overrides`, `PATH` zenginleştirme + `.exe`/`.cmd`/`.bat` keşfi, `CommandRunner: Send + Sync` ve `SystemCommandRunner` (`argv`/`sh -c`/`cmd /C`, süreç-bazlı `Command::env`, `SpawnNotFound`, `TerminatedBySignal`) birim ve çapraz-OS mantık testleriyle doğrulanır.

**Ön koşul** `D1-saadettinBerber` `main` üzerinde doğrulandı.

**Dal / worktree** `feat/platform-boundary` (sahiplik: yalnız `crates/check-it-platform/**`)

**Kapsanan refactor** [`R1`](sub-agent/R1.md)

## Test sınırı

Birim testler `crates/check-it-platform/src/**/tests` (`#[cfg(test)] mod tests`) altında `TargetOs` değerlerini parametre geçerek üç işletim sisteminin mantığını macOS/Linux/Windows'ta deterministik sınar; gerçek süreç testleri `tests/` altında veya kısa platform-uygun çağrılarla çalışır.

## Kısa yolculuklar

### Y1 · Yol normalizasyonu ve Windows `\\?\` temizliği
- **Testler:** `normalizes_backslashes_and_strips_windows_extended_prefix`, `resolves_dot_and_parent_segments_lexically_when_path_missing`, `canonicalizes_existing_path_and_strips_relative_dot_slash`
- **Red:** Yol normalizasyon yardımcıları yok; `\\?\` öneki ve `\` ayırıcıları temizlenmiyor.
- **Green:** `normalize_relative_path` ve `canonicalize_or_lexical` eklenir; testler + `rust-check` + 4 zorunlu kontrol geçer.

### Y2 · `TargetOs` ve `PlatformDirs::for_os_with_overrides`
- **Testler:** `resolves_default_config_and_temp_dirs_for_macos_linux_and_windows`, `respects_non_empty_overrides_and_ignores_blank_overrides`
- **Red:** `TargetOs` ve `PlatformDirs` türleri henüz yok.
- **Green:** `TargetOs` (`MacOs`, `Linux`, `Windows`) ve `PlatformDirs::detect` / `for_os_with_overrides` eklenir; testler ve doğrulama döngüsü geçer.

### Y3 · `PATH` zenginleştirme ve yürütülebilir keşfi
- **Testler:** `finds_windows_cmd_and_bat_extensions_for_bare_tool_name`, `augments_path_without_duplicates_preserving_search_order`
- **Red:** `find_executable_in_dirs` ve `augmented_path_env` henüz yok.
- **Green:** `find_executable`, `find_executable_in_dirs` ve `augmented_path_env` uygulanır; testler ve doğrulama döngüsü geçer.

### Y4 · `CommandRunner: Send + Sync` ve `SystemCommandRunner`
- **Testler:** `maps_missing_executable_to_spawn_not_found`, `builds_shell_spec_for_unix_and_windows`, `passes_env_vars_per_process_without_mutating_parent_env`, `command_runner_is_send_and_sync`
- **Red:** `CommandRunner` trait'i, `SpawnNotFound` / `TerminatedBySignal` varyantları ve süreç-bazlı `Command::env` sözleşmesi yok.
- **Green:** `CommandSpec` (`new` doğrudan `argv`, `shell` için `sh -c`/`cmd /C`, süreç-bazlı `.env()`), `CommandOutput`, `PlatformError` (`SpawnNotFound`, `SpawnFailed`, `TerminatedBySignal` — `status.code() == None`) ve `CommandRunner: Send + Sync` + `SystemCommandRunner` (iki pipe okuyucu thread ile deadlock'suz) uygulanır. Not: Windows `shell` modunda `cmd.exe` bulunduğu için `SpawnNotFound` yalnız doğrudan `argv` ve önkoşul kontrolünde tetiklenir.

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `CommandRunner: Send + Sync` derleme zamanında doğrulandı.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
