# `D2-saadettinBerber` — `check-it-core`: saf çekirdek model

**Kabul koşulu** OS'siz `ConfigLayer`/`EffectiveConfig` birleştirme, `StepKind`/`StepSpec`/`FlowSpec`/`ExecutionPlan`, `LineRange`/`Location`/`DiffScope` filtreleme, açık kural çifti tabanlı gölgeleme/tekilleştirme/biçim indirgeme, `Report`/`FileGroup`/`--strict`/`ExitOutcome` (`0`/`1`/`2`) ve ayrık `WarningLogEntry`/`PrunePlan` saf birim testleriyle doğrulanır.

**Ön koşul** `D1-saadettinBerber` `main` üzerinde doğrulandı.

**Dal / worktree** `feat/core-domain` (sahiplik: yalnız `crates/check-it-core/**`)

**Kapsanan refactor** [`R1`](sub-agent/R1.md)

## Test sınırı

Tüm testler `crates/check-it-core/src/**/tests` (`#[cfg(test)] mod tests`) altında sıfır I/O, sıfır OS, sıfır süreç olarak çalışır. İç `enum`'larda `#[non_exhaustive]` kullanılmaz.

## Kısa yolculuklar

### Y1 · Katman birleştirme, `kind` değişim reddi ve `EnvPatch`
- **Testler:** `merges_layers_with_last_wins_scalars_and_array_replacement`, `applies_env_patch_set_and_remove_across_layers`, `rejects_step_kind_change_across_layers`, `disables_step_without_deleting_upper_layer_definition`
- **Red:** Henüz `ConfigLayer` birleştirici ve `EnvPatch`/`StepKind` kuralları yok; testler derlenmez veya beklenen hata/birleştirme sonucunu üretmez.
- **Green:** `ConfigLayer`, `EffectiveConfig`, `StepKind` (`Builtin`, `Argv(Vec<String>)`, `Shell(String)`), `EnvPatch` (`Set(String)`, `Remove`) ve `merge_layers()` eklenir; testler + `rust-check` + `cargo tree -p check-it-core --edges normal` + 4 zorunlu kontrol yeşil geçer.

### Y2 · Akış ve yürütme planı
- **Testler:** `builds_execution_plan_preserving_parallel_and_serial_groups`, `marks_plan_diff_scoped_according_to_flow_definition`, `excludes_disabled_steps_and_rejects_unknown_step_references`
- **Red:** `FlowSpec`/`ExecutionPlan` planlayıcısı yok; kapalı adımların atlanması ve bilinmeyen adım kimliği reddi doğrulanamıyor.
- **Green:** `StepSpec`, `FlowSpec`, `ExecutionPlan`, `PlanStep` ve `build_plan()` uygulanır; testler ve doğrulama döngüsü geçer.

### Y3 · Doğrulanmış kapsam, gölgeleme, tekilleştirme ve biçim indirgeme
- **Testler:** `line_range_rejects_zero_or_inverted_bounds`, `location_normalizes_separators_and_relative_prefix`, `filters_findings_to_diff_scope_and_includes_whole_untracked_file`, `shadows_warning_only_for_configured_rule_pair_on_same_location`, `deduplicates_identical_findings_and_collapses_format_findings_per_file`
- **Red:** `LineRange`/`Location` kurucuları, `DiffScope` filtresi ve kural-çifti gölgeleme henüz yok.
- **Green:** `LineRange::new`, `Location::new`, `DiffScope`, `Finding`, `Severity` ve bulgu süzme/gruplama saf fonksiyonları yazılır; testler ve doğrulama döngüsü geçer.

### Y4 · Raporlama, `--strict`, çıkış kodu ve günlük/budama ayrımı
- **Testler:** `groups_only_errors_in_default_mode_and_moves_warnings_to_log`, `strict_mode_promotes_warnings_to_stdout_and_exits_one`, `environment_error_always_overrides_findings_with_exit_two`, `formats_warning_log_name_and_content_from_parameters`, `selects_warning_logs_older_than_seven_days_for_pruning`
- **Red:** `Report`, `ExitOutcome`, `WarningLogEntry` ve `PrunePlan` ayrımı yok.
- **Green:** `ToolOutcome`, `FileGroup`, `Report`, `ExitOutcome` (`0`/`1`/`2`), `WarningLogEntry` (parametre olarak `timestamp`, `pid`, `seq`) ve `PrunePlan` (epoch sn parametreli 7 gün kuralı) eklenir; testler ve doğrulama döngüsü geçer.

## Bitiş

- [ ] Y1–Y4 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `cargo tree -p check-it-core --edges normal` sıfır dış bağımlılık gösteriyor.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
