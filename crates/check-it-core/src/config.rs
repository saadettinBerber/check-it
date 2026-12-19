use std::collections::BTreeMap;

use crate::error::CoreError;
use crate::finding::ShadowRule;
use crate::plan::FlowSpec;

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
    pub flows: BTreeMap<String, FlowSpec>,
    pub shadow_rules: Vec<ShadowRule>,
    pub defaults: DefaultsLayer,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveConfig {
    pub steps: BTreeMap<String, StepSpec>,
    pub flows: BTreeMap<String, FlowSpec>,
    pub shadow_rules: Vec<ShadowRule>,
    pub strict: bool,
    pub timeout_secs: Option<u64>,
}

pub fn merge_layers(layers: &[ConfigLayer]) -> Result<EffectiveConfig, CoreError> {
    let mut effective = EffectiveConfig::default();
    for layer in layers {
        apply_defaults(&mut effective, &layer.defaults);
        apply_flows(&mut effective, &layer.flows);
        if !layer.shadow_rules.is_empty() {
            effective.shadow_rules = layer.shadow_rules.clone();
        }
        for (step_id, patch) in &layer.steps {
            let origin = patch.origin.unwrap_or(layer.origin);
            let update = StepPatch {
                step_id,
                patch,
                origin,
            };
            apply_step_layer(&mut effective.steps, update)?;
        }
    }
    Ok(effective)
}

fn apply_defaults(effective: &mut EffectiveConfig, defaults: &DefaultsLayer) {
    if let Some(strict) = defaults.strict {
        effective.strict = strict;
    }
    if let Some(timeout_secs) = defaults.timeout_secs {
        effective.timeout_secs = Some(timeout_secs);
    }
}

fn apply_flows(effective: &mut EffectiveConfig, flows: &BTreeMap<String, FlowSpec>) {
    for (name, spec) in flows {
        effective.flows.insert(name.clone(), spec.clone());
    }
}

struct StepPatch<'a> {
    step_id: &'a str,
    patch: &'a StepLayer,
    origin: LayerOrigin,
}

fn apply_step_layer(
    steps: &mut BTreeMap<String, StepSpec>,
    update: StepPatch<'_>,
) -> Result<(), CoreError> {
    match steps.get_mut(update.step_id) {
        Some(existing) => merge_existing_step(existing, update.patch, update.origin),
        None => {
            let step = create_step(update.step_id, update.patch, update.origin)?;
            steps.insert(update.step_id.to_owned(), step);
            Ok(())
        }
    }
}

fn create_step(
    step_id: &str,
    patch: &StepLayer,
    origin: LayerOrigin,
) -> Result<StepSpec, CoreError> {
    let kind = patch
        .kind
        .clone()
        .ok_or_else(|| CoreError::MissingStepKind {
            step_id: step_id.to_owned(),
            origin,
        })?;
    let mut env = BTreeMap::new();
    apply_env_patches(&mut env, &patch.env);
    Ok(StepSpec {
        id: step_id.to_owned(),
        enabled: patch.enabled.unwrap_or(true),
        kind,
        args: patch.args.clone().unwrap_or_default(),
        requires: patch.requires.clone().unwrap_or_default(),
        env,
        working_dir: patch.working_dir.clone(),
        timeout_secs: patch.timeout_secs,
        origin,
    })
}

fn merge_existing_step(
    existing: &mut StepSpec,
    patch: &StepLayer,
    origin: LayerOrigin,
) -> Result<(), CoreError> {
    validate_kind_change(existing, patch, origin)?;
    apply_step_fields(existing, patch, origin);
    apply_env_patches(&mut existing.env, &patch.env);
    Ok(())
}

fn validate_kind_change(
    existing: &StepSpec,
    patch: &StepLayer,
    origin: LayerOrigin,
) -> Result<(), CoreError> {
    let Some(next_kind) = patch.kind.as_ref() else {
        return Ok(());
    };
    let previous = existing.kind.family();
    let next = next_kind.family();
    if previous != next {
        return Err(CoreError::StepKindChanged {
            step_id: existing.id.clone(),
            previous,
            next,
            origin,
        });
    }
    Ok(())
}

fn apply_step_fields(existing: &mut StepSpec, patch: &StepLayer, origin: LayerOrigin) {
    if let Some(enabled) = patch.enabled {
        existing.enabled = enabled;
    }
    if let Some(kind) = patch.kind.as_ref() {
        existing.kind = kind.clone();
    }
    if let Some(args) = patch.args.as_ref() {
        existing.args = args.clone();
    }
    if let Some(requires) = patch.requires.as_ref() {
        existing.requires = requires.clone();
    }
    if let Some(working_dir) = patch.working_dir.as_ref() {
        existing.working_dir = Some(working_dir.clone());
    }
    if let Some(timeout_secs) = patch.timeout_secs {
        existing.timeout_secs = Some(timeout_secs);
    }
    existing.origin = origin;
}

fn apply_env_patches(env: &mut BTreeMap<String, String>, patches: &BTreeMap<String, EnvPatch>) {
    for (key, patch) in patches {
        match patch {
            EnvPatch::Set(value) => {
                env.insert(key.clone(), value.clone());
            }
            EnvPatch::Remove => {
                env.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        ConfigLayer, DefaultsLayer, EnvPatch, LayerOrigin, StepKind, StepKindFamily, StepLayer,
        merge_layers,
    };
    use crate::error::CoreError;
    use crate::finding::ShadowRule;

    fn builtin_step(tool: &str, args: &[&str], requires: &[&str]) -> StepLayer {
        StepLayer {
            kind: Some(StepKind::Builtin {
                tool: tool.to_owned(),
            }),
            args: Some(owned_vec(args)),
            requires: Some(owned_vec(requires)),
            ..StepLayer::default()
        }
    }

    fn owned_vec(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn single_step_layer(origin: LayerOrigin, step_id: &str, step: StepLayer) -> ConfigLayer {
        ConfigLayer {
            origin,
            steps: BTreeMap::from([(step_id.to_owned(), step)]),
            flows: BTreeMap::new(),
            shadow_rules: Vec::new(),
            defaults: DefaultsLayer::default(),
        }
    }

    fn with_defaults(mut layer: ConfigLayer, defaults: DefaultsLayer) -> ConfigLayer {
        layer.defaults = defaults;
        layer
    }

    fn lint_base_layer() -> ConfigLayer {
        let step = StepLayer {
            working_dir: Some(".".to_owned()),
            timeout_secs: Some(30),
            ..builtin_step("clippy", &["--all-targets"], &["cargo"])
        };
        let defaults = DefaultsLayer {
            strict: Some(false),
            timeout_secs: Some(60),
        };
        with_defaults(
            single_step_layer(LayerOrigin::Embedded, "lint", step),
            defaults,
        )
    }

    fn lint_override_layer() -> ConfigLayer {
        let step = StepLayer {
            args: Some(vec!["--lib".to_owned()]),
            requires: Some(vec!["rustup".to_owned()]),
            working_dir: Some("crates".to_owned()),
            timeout_secs: Some(90),
            ..StepLayer::default()
        };
        let defaults = DefaultsLayer {
            strict: Some(true),
            timeout_secs: Some(120),
        };
        with_defaults(
            single_step_layer(LayerOrigin::Project, "lint", step),
            defaults,
        )
    }

    fn env_layer(origin: LayerOrigin, step: StepLayer, pairs: &[(&str, EnvPatch)]) -> ConfigLayer {
        let env = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        single_step_layer(origin, "check", StepLayer { env, ..step })
    }

    #[test]
    fn merges_layers_with_last_wins_scalars_and_array_replacement() {
        let merged =
            merge_layers(&[lint_base_layer(), lint_override_layer()]).expect("layers should merge");
        let lint = merged.steps.get("lint").expect("lint step must exist");

        assert!(merged.strict);
        assert_eq!(merged.timeout_secs, Some(120));
        assert!(lint.enabled);
        assert_eq!(lint.origin, LayerOrigin::Project);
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
    }

    #[test]
    fn applies_env_patch_set_and_remove_across_layers() {
        let base_env = [
            ("RUSTFLAGS", EnvPatch::Set("-D warnings".to_owned())),
            ("COLOR", EnvPatch::Set("always".to_owned())),
        ];
        let local_env = [
            ("COLOR", EnvPatch::Remove),
            ("CARGO_TERM_COLOR", EnvPatch::Set("never".to_owned())),
        ];
        let base = env_layer(
            LayerOrigin::Embedded,
            builtin_step("clippy", &[], &[]),
            &base_env,
        );
        let local = env_layer(LayerOrigin::WorktreeLocal, StepLayer::default(), &local_env);
        let merged = merge_layers(&[base, local]).expect("env patches should merge");
        let expected = BTreeMap::from([
            ("RUSTFLAGS".to_owned(), "-D warnings".to_owned()),
            ("CARGO_TERM_COLOR".to_owned(), "never".to_owned()),
        ]);
        assert_eq!(merged.steps["check"].env, expected);
    }

    #[test]
    fn rejects_step_kind_change_across_layers() {
        let base = single_step_layer(
            LayerOrigin::Project,
            "format",
            builtin_step("rustfmt", &[], &[]),
        );
        let shell_override = StepLayer {
            kind: Some(StepKind::Shell("echo nope".to_owned())),
            ..StepLayer::default()
        };
        let worktree = single_step_layer(LayerOrigin::WorktreeLocal, "format", shell_override);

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
        let env = BTreeMap::from([("FOO".to_owned(), EnvPatch::Set("bar".to_owned()))]);
        let base_step = StepLayer {
            env,
            ..builtin_step("clippy", &["--all-targets"], &["cargo"])
        };
        let disable_step = StepLayer {
            enabled: Some(false),
            ..StepLayer::default()
        };
        let base = single_step_layer(LayerOrigin::Global, "lint", base_step);
        let disable = single_step_layer(LayerOrigin::WorktreeGitDir, "lint", disable_step);
        let merged = merge_layers(&[base, disable]).expect("disabling should succeed");
        let lint = &merged.steps["lint"];
        assert!(!lint.enabled);
        assert_eq!(lint.args, vec!["--all-targets".to_owned()]);
        assert_eq!(lint.requires, vec!["cargo".to_owned()]);
        assert_eq!(lint.env.get("FOO").map(String::as_str), Some("bar"));
        assert_eq!(lint.kind, builtin_kind("clippy"));
    }

    fn builtin_kind(tool: &str) -> StepKind {
        StepKind::Builtin {
            tool: tool.to_owned(),
        }
    }

    fn shadow_rule(error_rule: &str, warning_rule: &str) -> ShadowRule {
        ShadowRule {
            error_rule: error_rule.to_owned(),
            warning_rule: warning_rule.to_owned(),
        }
    }

    fn shadow_layer(origin: LayerOrigin, rules: Vec<ShadowRule>) -> ConfigLayer {
        ConfigLayer {
            origin,
            steps: BTreeMap::new(),
            flows: BTreeMap::new(),
            shadow_rules: rules,
            defaults: DefaultsLayer::default(),
        }
    }

    #[test]
    fn appends_and_deduplicates_shadow_rules_across_layers() {
        let embedded = shadow_layer(
            LayerOrigin::Embedded,
            vec![
                shadow_rule("methodLengthError", "methodLengthWarning"),
                shadow_rule("statementCountError", "methodLengthWarning"),
            ],
        );
        let project = shadow_layer(
            LayerOrigin::Project,
            vec![
                shadow_rule("methodLengthError", "methodLengthWarning"),
                shadow_rule("customError", "customWarning"),
            ],
        );
        let local = shadow_layer(
            LayerOrigin::WorktreeLocal,
            vec![shadow_rule("customError", "customWarning")],
        );

        let merged = merge_layers(&[embedded, project, local]).expect("layers should merge");

        assert_eq!(
            merged.shadow_rules,
            vec![
                shadow_rule("methodLengthError", "methodLengthWarning"),
                shadow_rule("statementCountError", "methodLengthWarning"),
                shadow_rule("customError", "customWarning"),
            ]
        );
    }
}
