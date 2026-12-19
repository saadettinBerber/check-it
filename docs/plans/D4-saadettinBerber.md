# `D4-saadettinBerber` — `check-it-git`: Git diff ve worktree

**Kabul koşulu** Unified diff `-U0 --relative` ayrıştırma, repo/worktree kökü, izlenmeyen dosyalar, `merge-base`, boş repo (unborn `HEAD`), geçersiz `--since` ve git dışı dizin tipli hataları birim ve geçici yerel git/`git worktree add` entegrasyon testleriyle `DiffScope` üzerinden doğrulanır.

**Ön koşul** [`R1`](sub-agent/R1.md) tamamlandı.

**Dal / worktree** `feat/git-diff-scope` (sahiplik: yalnız `crates/check-it-git/**`)

**Kapsanan refactor** [`R2`](sub-agent/R2.md)

## Test sınırı

- Saf unified-diff ayrıştırıcı: `crates/check-it-git/src/**/tests` (`#[cfg(test)] mod tests`).
- Gerçek Git/worktree davranışı: `crates/check-it-git/tests/git_scope_integration.rs` (geçici dizinde `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`, `GIT_TERMINAL_PROMPT=0`, `-c core.hooksPath=/dev/null`, `-c commit.gpgsign=false`).

## Kısa yolculuklar

### Y1 · Unified diff `-U0` hunk ayrıştırma
- **Testler:** `parses_added_and_modified_line_ranges`, `pure_deletion_hunk_marks_both_neighbor_lines`, `strips_trailing_tab_from_paths_with_spaces`
- **Red:** Hunk ayrıştırıcı yok; saf silmede `(start, start + 1)` komşuları ve boşluklu dosya yolları üretilmiyor.
- **Green:** `parse_unified_diff_hunks` (`start == 0` için `1`e güvenli kenetlenme ile `LineRange` üretir) eklenir; testler + `rust-check` + 4 zorunlu kontrol geçer.

### Y2 · Repo/worktree kökü, izlenmeyen dosyalar ve `merge-base`
- **Testler:** `collects_tracked_and_untracked_files_relative_to_worktree_root`, `resolves_distinct_git_dir_for_linked_worktree`, `computes_merge_base_between_branch_and_head`
- **Red:** `GitInspector` / `diff_scope` ve worktree `git-dir` sorguları yok.
- **Green:** `check-it-platform::CommandRunner` üzerinden `-c core.quotepath=false`, `GIT_TERMINAL_PROMPT=0` ve `--relative` ile repo/worktree kökü, `git-dir`, izlenmeyen dosyalar ve `merge-base` uygulanır; testler ve doğrulama döngüsü geçer.

### Y3 · Sınır ve hata durumları
- **Testler:** `empty_repo_before_first_commit_treats_untracked_files_as_new`, `invalid_since_commit_returns_typed_error`, `outside_git_repo_returns_not_a_repository_error`
- **Red:** Unborn `HEAD` hata verip patlıyor; geçersiz `--since` ve git dışı dizin ayrıştırılmıyor.
- **Green:** `GitError` (`NotARepository`, `InvalidRevision`, `CommandFailed`) tanımlanır; boş repoda (unborn `HEAD`) tüm izlenmeyen dosyalar yeni (`WholeFile`) olarak `DiffScope`'a eklenir. Alt crate `stderr` yazmaz, yalnız tipli `Result` döner.

## Bitiş

- [ ] Y1–Y3 Red ve Green kanıtları ile commit'ler hazır.
- [ ] `rust-check` ve 4 zorunlu kontrol yeşil.
