use std::collections::BTreeMap;

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerOrigin {
    Embedded,
    Global,
    Project,
    WorktreeGitDir,
    WorktreeLocal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKindFamily {
    Builtin,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepKind {
    Builtin { tool: String },
    Argv(Vec<String>),
    Shell(String),
}

impl StepKind {
    pub fn family(&self) -> StepKindFamily {
        match self {
            Self::Builtin { .. } => StepKindFamily::Builtin,
            Self::Argv(_) | Self::Shell(_) => StepKindFamily::Custom,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvPatch {
    Set(String),
    Remove,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepLayer {
    pub enabled: Option<bool>,
    pub kind: Option<StepKind>,
    pub args: Option<Vec<String>>,
    pub requires: Option<Vec<String>>,
    pub env: BTreeMap<String, EnvPatch>,
    pub working_dir: Option<String>,
    pub timeout_secs: Option<u64>,
    pub origin: Option<LayerOrigin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepSpec {
    pub id: String,
    pub enabled: bool,
    pub kind: StepKind,
    pub args: Vec<String>,
    pub requires: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub working_dir: Option<String>,
    pub timeout_secs: Option<u64>,
    pub origin: LayerOrigin,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultsLayer {
    pub strict: Option<bool>,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigLayer {
    pub origin: LayerOrigin,
    pub steps: BTreeMap<String, StepLayer>,
    pub defaults: DefaultsLayer,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveConfig {
    pub steps: BTreeMap<String, StepSpec>,
    pub strict: bool,
    pub timeout_secs: Option<u64>,
}

pub fn merge_layers(_layers: &[ConfigLayer]) -> Result<EffectiveConfig, CoreError> {
    Ok(EffectiveConfig::default())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        ConfigLayer, DefaultsLayer, EnvPatch, LayerOrigin, StepKind, StepKindFamily, StepLayer,
        merge_layers,
    };
    use crate::error::CoreError;

    fn builtin_step(tool: &str, args: &[&str], requires: &[&str]) -> StepLayer {
        StepLayer {
            kind: Some(StepKind::Builtin {
                tool: tool.to_owned(),
            }),
            args: Some(args.iter().map(|item| (*item).to_owned()).collect()),
            requires: Some(requires.iter().map(|item| (*item).to_owned()).collect()),
            ..StepLayer::default()
        }
    }

    #[test]
    fn merges_layers_with_last_wins_scalars_and_array_replacement() {
        let embedded = ConfigLayer {
            origin: LayerOrigin::Embedded,
            steps: BTreeMap::from([(
                "lint".to_owned(),
                StepLayer {
                    working_dir: Some(".".to_owned()),
                    timeout_secs: Some(30),
                    ..builtin_step("clippy", &["--all-targets"], &["cargo"])
                },
            )]),
            defaults: DefaultsLayer {
                strict: Some(false),
                timeout_secs: Some(60),
            },
        };
        let project = ConfigLayer {
            origin: LayerOrigin::Project,
            steps: BTreeMap::from([(
                "lint".to_owned(),
                StepLayer {
                    args: Some(vec!["--lib".to_owned()]),
                    requires: Some(vec!["rustup".to_owned()]),
                    working_dir: Some("crates".to_owned()),
                    timeout_secs: Some(90),
                    ..StepLayer::default()
                },
            )]),
            defaults: DefaultsLayer {
                strict: Some(true),
                timeout_secs: Some(120),
            },
        };

        let merged = merge_layers(&[embedded, project]).expect("layers should merge");
        let lint = merged.steps.get("lint").expect("lint step must exist");

        assert!(merged.strict);
        assert_eq!(merged.timeout_secs, Some(120));
        assert!(lint.enabled);
        assert_eq!(
            lint.kind,
            StepKind::Builtin {
                tool: "clippy".to_owned()
            }
        );
        assert_eq!(lint.args, vec!["--lib".to_owned()]);
        assert_eq!(lint.requires, vec!["rustup".to_owned()]);
        assert_eq!(lint.working_dir.as_deref(), Some("crates"));
        assert_eq!(lint.timeout_secs, Some(90));
        assert_eq!(lint.origin, LayerOrigin::Project);
    }

    #[test]
    fn applies_env_patch_set_and_remove_across_layers() {
        let base = ConfigLayer {
            origin: LayerOrigin::Embedded,
            steps: BTreeMap::from([(
                "check".to_owned(),
                StepLayer {
                    env: BTreeMap::from([
                        ("RUSTFLAGS".to_owned(), EnvPatch::Set("-D warnings".to_owned())),
                        ("COLOR".to_owned(), EnvPatch::Set("always".to_owned())),
                    ]),
                    ..builtin_step("clippy", &[], &[])
                },
            )]),
            defaults: DefaultsLayer::default(),
        };
        let local = ConfigLayer {
            origin: LayerOrigin::WorktreeLocal,
            steps: BTreeMap::from([(
                "check".to_owned(),
                StepLayer {
                    env: BTreeMap::from([
                        ("COLOR".to_owned(), EnvPatch::Remove),
                        ("CARGO_TERM_COLOR".to_owned(), EnvPatch::Set("never".to_owned())),
                    ]),
                    ..StepLayer::default()
                },
            )]),
            defaults: DefaultsLayer::default(),
        };

        let merged = merge_layers(&[base, local]).expect("env patches should merge");
        let check = merged.steps.get("check").expect("check step must exist");

        assert_eq!(
            check.env,
            BTreeMap::from([
                ("RUSTFLAGS".to_owned(), "-D warnings".to_owned()),
                ("CARGO_TERM_COLOR".to_owned(), "never".to_owned()),
            ])
        );
    }

    #[test]
    fn rejects_step_kind_change_across_layers() {
        let base = ConfigLayer {
            origin: LayerOrigin::Project,
            steps: BTreeMap::from([("format".to_owned(), builtin_step("rustfmt", &[], &[]))]),
            defaults: DefaultsLayer::default(),
        };
        let worktree = ConfigLayer {
            origin: LayerOrigin::WorktreeLocal,
            steps: BTreeMap::from([(
                "format".to_owned(),
                StepLayer {
                    kind: Some(StepKind::Shell("echo nope".to_owned())),
                    ..StepLayer::default()
                },
            )]),
            defaults: DefaultsLayer::default(),
        };

        let result = merge_layers(&[base, worktree]);

        assert_eq!(
            result,
            Err(CoreError::StepKindChanged {
                step_id: "format".to_owned(),
                previous: StepKindFamily::Builtin,
                next: StepKindFamily::Custom,
                origin: LayerOrigin::WorktreeLocal,
            })
        );
    }

    #[test]
    fn disables_step_without_deleting_upper_layer_definition() {
        let base = ConfigLayer {
            origin: LayerOrigin::Global,
            steps: BTreeMap::from([(
                "lint".to_owned(),
                StepLayer {
                    env: BTreeMap::from([("FOO".to_owned(), EnvPatch::Set("bar".to_owned()))]),
                    ..builtin_step("clippy", &["--all-targets"], &["cargo"])
                },
            )]),
            defaults: DefaultsLayer::default(),
        };
        let disable_layer = ConfigLayer {
            origin: LayerOrigin::WorktreeGitDir,
            steps: BTreeMap::from([(
                "lint".to_owned(),
                StepLayer {
                    enabled: Some(false),
                    ..StepLayer::default()
                },
            )]),
            defaults: DefaultsLayer::default(),
        };

        let merged = merge_layers(&[base, disable_layer]).expect("disabling should succeed");
        let lint = merged.steps.get("lint").expect("step definition must stay");

        assert!(!lint.enabled);
        assert_eq!(lint.args, vec!["--all-targets".to_owned()]);
        assert_eq!(lint.requires, vec!["cargo".to_owned()]);
        assert_eq!(lint.env.get("FOO").map(String::as_str), Some("bar"));
        assert_eq!(
            lint.kind,
            StepKind::Builtin {
                tool: "clippy".to_owned()
            }
        );
    }
}
