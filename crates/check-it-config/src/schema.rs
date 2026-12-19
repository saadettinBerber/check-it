use std::collections::BTreeMap;

use check_it_core::{
    ConfigLayer, DefaultsLayer, EnvPatch, FlowGroup, FlowSpec, LayerOrigin, ShadowRule, StepKind,
    StepLayer,
};
use check_it_platform::TargetOs;
use serde::Deserialize;

use crate::error::ConfigError;

/// Supported configuration schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// Serialization format of a configuration layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    Yaml,
    Json,
}

impl ConfigFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yaml => "yaml",
            Self::Json => "json",
        }
    }
}

/// Layer provenance and target OS used while parsing and flattening one layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerContext {
    pub origin: LayerOrigin,
    pub os: TargetOs,
}

impl LayerContext {
    pub const fn new(origin: LayerOrigin, os: TargetOs) -> Self {
        Self { origin, os }
    }
}

/// Parses, validates, and OS-flattens a single YAML or JSON configuration layer.
pub fn parse_layer_str(
    content: &str,
    format: ConfigFormat,
    context: LayerContext,
) -> Result<ConfigLayer, ConfigError> {
    let raw = deserialize_raw_layer(content, format, context.origin)?;
    check_schema_version(raw.schema_version)?;
    convert_raw_layer(raw, context)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawLayer {
    pub schema_version: u32,
    pub defaults: Option<RawDefaults>,
    #[serde(default)]
    pub steps: BTreeMap<String, RawStep>,
    #[serde(default)]
    pub flows: BTreeMap<String, RawFlow>,
    pub shadow_rules: Option<Vec<RawShadowRule>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawDefaults {
    pub strict: Option<bool>,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RawStepKindType {
    Builtin,
    Custom,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawStep {
    pub kind: Option<RawStepKindType>,
    pub tool: Option<String>,
    pub argv: Option<Vec<String>>,
    pub shell: Option<String>,
    pub enabled: Option<bool>,
    pub args: Option<Vec<String>>,
    pub requires: Option<Vec<String>>,
    #[serde(default)]
    pub env: BTreeMap<String, Option<String>>,
    pub working_dir: Option<String>,
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub os: BTreeMap<String, RawOsOverride>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawOsOverride {
    pub argv: Option<Vec<String>>,
    pub shell: Option<String>,
    pub enabled: Option<bool>,
    pub args: Option<Vec<String>>,
    pub requires: Option<Vec<String>>,
    #[serde(default)]
    pub env: BTreeMap<String, Option<String>>,
    pub working_dir: Option<String>,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawFlow {
    pub diff_scoped: Option<bool>,
    pub parallel: Option<Vec<String>>,
    pub serial: Option<Vec<String>>,
    pub groups: Option<Vec<RawFlowGroup>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawFlowGroup {
    pub parallel: Option<Vec<String>>,
    pub serial: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawShadowRule {
    pub error_rule: String,
    pub warning_rule: String,
}

fn deserialize_raw_layer(
    content: &str,
    format: ConfigFormat,
    origin: LayerOrigin,
) -> Result<RawLayer, ConfigError> {
    match format {
        ConfigFormat::Yaml => serde_yaml_ng::from_str(content).map_err(|err| ConfigError::Parse {
            format: format.as_str(),
            origin,
            message: err.to_string(),
        }),
        ConfigFormat::Json => serde_json::from_str(content).map_err(|err| ConfigError::Parse {
            format: format.as_str(),
            origin,
            message: err.to_string(),
        }),
    }
}

fn check_schema_version(found: u32) -> Result<(), ConfigError> {
    if found != SCHEMA_VERSION {
        return Err(ConfigError::UnsupportedSchemaVersion {
            found,
            expected: SCHEMA_VERSION,
        });
    }
    Ok(())
}

fn convert_raw_layer(raw: RawLayer, context: LayerContext) -> Result<ConfigLayer, ConfigError> {
    let steps = raw
        .steps
        .into_iter()
        .map(|(id, step)| (id, convert_step(step, context.os)))
        .collect();
    let flows = convert_flows(raw.flows)?;
    Ok(ConfigLayer {
        origin: context.origin,
        steps,
        flows,
        shadow_rules: convert_shadow_rules(raw.shadow_rules),
        defaults: convert_defaults(raw.defaults),
    })
}

fn convert_defaults(raw: Option<RawDefaults>) -> DefaultsLayer {
    let Some(defaults) = raw else {
        return DefaultsLayer::default();
    };
    DefaultsLayer {
        strict: defaults.strict,
        timeout_secs: defaults.timeout_secs,
    }
}

fn convert_step(mut raw: RawStep, active_os: TargetOs) -> StepLayer {
    let mut step = StepLayer {
        enabled: raw.enabled,
        kind: take_base_kind(&mut raw),
        args: raw.args,
        requires: raw.requires,
        env: convert_env_patches(raw.env),
        working_dir: raw.working_dir,
        timeout_secs: raw.timeout_secs,
        origin: None,
    };
    if let Some(override_block) = raw.os.remove(active_os.config_key()) {
        apply_os_override(&mut step, override_block);
    }
    step
}

fn take_base_kind(raw: &mut RawStep) -> Option<StepKind> {
    match raw.kind {
        Some(RawStepKindType::Builtin) => raw.tool.take().map(|tool| StepKind::Builtin { tool }),
        Some(RawStepKindType::Custom) | None => command_kind(raw.argv.take(), raw.shell.take()),
    }
}

fn command_kind(argv: Option<Vec<String>>, shell: Option<String>) -> Option<StepKind> {
    if let Some(args) = argv {
        return Some(StepKind::Argv(args));
    }
    shell.map(StepKind::Shell)
}

fn apply_os_override(step: &mut StepLayer, os_override: RawOsOverride) {
    if let Some(enabled) = os_override.enabled {
        step.enabled = Some(enabled);
    }
    if let Some(kind) = command_kind(os_override.argv, os_override.shell) {
        step.kind = Some(kind);
    }
    if let Some(args) = os_override.args {
        step.args = Some(args);
    }
    if let Some(requires) = os_override.requires {
        step.requires = Some(requires);
    }
    if let Some(working_dir) = os_override.working_dir {
        step.working_dir = Some(working_dir);
    }
    if let Some(timeout_secs) = os_override.timeout_secs {
        step.timeout_secs = Some(timeout_secs);
    }
    step.env.extend(convert_env_patches(os_override.env));
}

fn convert_env_patches(raw: BTreeMap<String, Option<String>>) -> BTreeMap<String, EnvPatch> {
    raw.into_iter()
        .map(|(key, value)| {
            let patch = value.map_or(EnvPatch::Remove, EnvPatch::Set);
            (key, patch)
        })
        .collect()
}

fn convert_flows(
    raw_flows: BTreeMap<String, RawFlow>,
) -> Result<BTreeMap<String, FlowSpec>, ConfigError> {
    raw_flows
        .into_iter()
        .map(|(name, raw)| Ok((name.clone(), convert_flow(&name, raw)?)))
        .collect()
}

fn convert_flow(flow_name: &str, raw: RawFlow) -> Result<FlowSpec, ConfigError> {
    let groups = match (raw.groups, raw.parallel, raw.serial) {
        (Some(items), None, None) => convert_flow_groups(flow_name, items)?,
        (None, Some(steps), None) => vec![FlowGroup::Parallel(steps)],
        (None, None, Some(steps)) => vec![FlowGroup::Serial(steps)],
        _ => {
            return Err(ConfigError::InvalidFlow {
                flow_name: flow_name.to_owned(),
                reason: "specify exactly one of 'parallel', 'serial', or 'groups'".to_owned(),
            });
        }
    };
    Ok(FlowSpec {
        groups,
        diff_scoped: raw.diff_scoped.unwrap_or(true),
    })
}

fn convert_flow_groups(
    flow_name: &str,
    items: Vec<RawFlowGroup>,
) -> Result<Vec<FlowGroup>, ConfigError> {
    items
        .into_iter()
        .map(|group| match (group.parallel, group.serial) {
            (Some(steps), None) => Ok(FlowGroup::Parallel(steps)),
            (None, Some(steps)) => Ok(FlowGroup::Serial(steps)),
            _ => Err(ConfigError::InvalidFlow {
                flow_name: flow_name.to_owned(),
                reason: "each flow group must specify exactly one of 'parallel' or 'serial'"
                    .to_owned(),
            }),
        })
        .collect()
}

fn convert_shadow_rules(raw: Option<Vec<RawShadowRule>>) -> Vec<ShadowRule> {
    raw.unwrap_or_default()
        .into_iter()
        .map(|rule| ShadowRule {
            error_rule: rule.error_rule,
            warning_rule: rule.warning_rule,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use check_it_core::{EnvPatch, FlowGroup, FlowSpec, LayerOrigin, ShadowRule, StepKind};
    use check_it_platform::TargetOs;

    use super::{ConfigFormat, LayerContext, SCHEMA_VERSION, parse_layer_str};
    use crate::error::ConfigError;

    const FULL_LAYER_YAML: &str = r#"
schema_version: 1
defaults:
  strict: true
  timeout_secs: 90
steps:
  clippy:
    kind: builtin
    tool: clippy
    args: ["--all-targets"]
    requires: ["cargo", "clippy"]
    working_dir: "crates/app"
    timeout_secs: 45
flows:
  check:
    diff_scoped: true
    groups:
      - parallel: ["clippy"]
shadow_rules:
  - error_rule: "missing_docs"
    warning_rule: "dead_code"
"#;

    const FULL_LAYER_JSON: &str = r#"{
  "schema_version": 1,
  "defaults": { "strict": true, "timeout_secs": 90 },
  "steps": {
    "clippy": {
      "kind": "builtin",
      "tool": "clippy",
      "args": ["--all-targets"],
      "requires": ["cargo", "clippy"],
      "working_dir": "crates/app",
      "timeout_secs": 45
    }
  },
  "flows": {
    "check": {
      "diff_scoped": true,
      "groups": [{ "parallel": ["clippy"] }]
    }
  },
  "shadow_rules": [{ "error_rule": "missing_docs", "warning_rule": "dead_code" }]
}"#;

    const STEP_KINDS_YAML: &str = r#"
schema_version: 1
steps:
  fmt:
    kind: builtin
    tool: rustfmt
    enabled: false
    env:
      KEEP: "yes"
      DROP: null
  vet:
    kind: custom
    argv: ["cargo", "vet"]
  audit:
    kind: custom
    shell: "cargo audit --deny warnings"
"#;

    fn project_linux() -> LayerContext {
        LayerContext::new(LayerOrigin::Project, TargetOs::Linux)
    }

    #[test]
    fn parses_valid_yaml_and_json_layers_into_same_config_layer() {
        let from_yaml = parse_layer_str(FULL_LAYER_YAML, ConfigFormat::Yaml, project_linux())
            .expect("valid yaml should parse");
        let from_json = parse_layer_str(FULL_LAYER_JSON, ConfigFormat::Json, project_linux())
            .expect("valid json should parse");
        assert_eq!(from_yaml, from_json);
        assert_eq!(from_yaml.origin, LayerOrigin::Project);
        assert_eq!(from_yaml.defaults.strict, Some(true));
        assert_eq!(from_yaml.defaults.timeout_secs, Some(90));
        assert_eq!(from_yaml.flows.get("check"), Some(&expected_check_flow()));
        assert_eq!(from_yaml.shadow_rules, expected_shadow_rules());
    }

    fn expected_check_flow() -> FlowSpec {
        FlowSpec {
            groups: vec![FlowGroup::Parallel(vec!["clippy".to_owned()])],
            diff_scoped: true,
        }
    }

    fn expected_shadow_rules() -> Vec<ShadowRule> {
        vec![ShadowRule {
            error_rule: "missing_docs".to_owned(),
            warning_rule: "dead_code".to_owned(),
        }]
    }

    #[test]
    fn rejects_unknown_fields_and_unsupported_schema_version() {
        let unknown_field = "schema_version: 1\nmystery: true\n";
        let wrong_version = "schema_version: 2\n";
        let unknown_err = parse_layer_str(unknown_field, ConfigFormat::Yaml, project_linux());
        let version_err = parse_layer_str(wrong_version, ConfigFormat::Yaml, project_linux());
        assert!(matches!(unknown_err, Err(ConfigError::Parse { .. })));
        assert!(matches!(
            version_err,
            Err(ConfigError::UnsupportedSchemaVersion {
                found: 2,
                expected: SCHEMA_VERSION,
            })
        ));
    }

    #[test]
    fn parses_builtin_and_custom_argv_or_shell_steps_with_env_patch() {
        let layer = parse_layer_str(STEP_KINDS_YAML, ConfigFormat::Yaml, project_linux())
            .expect("steps should parse");
        assert_eq!(layer.steps["fmt"].enabled, Some(false));
        assert_eq!(
            layer.steps["fmt"].kind,
            Some(StepKind::Builtin {
                tool: "rustfmt".to_owned()
            })
        );
        assert_eq!(layer.steps["fmt"].env, expected_env_patch());
        assert_eq!(
            layer.steps["vet"].kind,
            Some(StepKind::Argv(vec!["cargo".to_owned(), "vet".to_owned()]))
        );
        assert_eq!(
            layer.steps["audit"].kind,
            Some(StepKind::Shell("cargo audit --deny warnings".to_owned()))
        );
    }

    fn expected_env_patch() -> BTreeMap<String, EnvPatch> {
        BTreeMap::from([
            ("KEEP".to_owned(), EnvPatch::Set("yes".to_owned())),
            ("DROP".to_owned(), EnvPatch::Remove),
        ])
    }
}
