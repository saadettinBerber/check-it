# `D1-saadettinBerber` — Workspace ve 6 crate iskeleti

**Kabul koşulu** `Cargo.toml` (`edition = "2024"`, `resolver = "3"`, `publish = false`), 6 dar crate iskeleti (`check-it-core` sıfır dış bağımlılık), `[[bin]] name = "check-it"`, `.gitignore` ve `Cargo.lock` (`serde_yaml_ng` dahil sürümler doğrulanır) oluşturulur; `cargo tree -p check-it-core --edges normal` ve 4 zorunlu kontrol yeşil geçer.

**Dal / worktree** `main` (başlangıç iskeleti; `git init` ve ilk commit ardından yürütülür)

**Kapsanan refactor** [`R1`](sub-agent/R1.md)

## Kısıtlar ve korunma yöntemleri

| Kısıt | Koruma | Doğrulama |
|---|---|---|
| `check-it-core` sıfır dış bağımlılık (`AGENTS.md`, `kb: pojos-and-declarative-infrastructure`) | `crates/check-it-core/Cargo.toml` içinde `[dependencies]` boş bırakılır | `cargo tree -p check-it-core --edges normal` |
| Tek yönlü crate DAG (`docs/architecture.md` §3) | Workspace member bağımlılıkları `core ← platform ← {git, config, adapters} ← cli` olarak kurulur | `cargo check --locked` |

## Adımlar

1. Kök `Cargo.toml` (`resolver = "3"`, `edition = "2024"`, `publish = false`, merkezi `[workspace.dependencies]`: `clap`, `dirs`, `serde`, `serde_json`, `serde_yaml_ng`, `tempfile`, `thiserror`, `toml`) ve `.gitignore` (`/target`, `.check-it.local.yaml`, `.DS_Store`) oluştur.
2. 6 crate iskeletini (`crates/check-it-core`, `check-it-platform`, `check-it-git`, `check-it-config`, `check-it-adapters`, `check-it-cli` ile `[[bin]] name = "check-it"`) oluştur; `publish = false` miras alınsın.
3. İç `enum`'larda `#[non_exhaustive]` kullanılmayacak; `check-it-core` yalnızca `std` kullanır.
4. `Cargo.lock` dosyasını kilitle (`serde_yaml_ng` ve diğer sürümlerin yerel önbellekten çözüldüğünü doğrula).

## Doğrulama

- `cargo tree -p check-it-core --edges normal` (hiçbir dış crate görünmemeli)
- `cargo check --locked`
- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked`
- *(Yalnız iskelet/yapılandırma işidir; yapay davranış testi yazılmaz.)*

## Bitiş

- [x] 6 crate ve `[[bin]] name = "check-it"` derleniyor.
- [x] `cargo tree -p check-it-core --edges normal` sıfır dış bağımlılık gösteriyor.
- [x] 4 zorunlu kontrol yeşil ve ilk iskelet commit'i `main` üzerinde kaydedildi.
