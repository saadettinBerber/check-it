use check_it_core::{ConfigLayer, LayerOrigin};
use check_it_platform::TargetOs;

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
    _content: &str,
    _format: ConfigFormat,
    _context: LayerContext,
) -> Result<ConfigLayer, ConfigError> {
    todo!("implement YAML/JSON layer parsing")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use check_it_core::{EnvPatch, FlowGroup, FlowSpec, LayerOrigin, ShadowRule, StepKind};
    use check_it_platform::TargetOs;

    use super::{ConfigFormat, LayerContext, SCHEMA_VERSION, parse_layer_str};
    use crate::error::ConfigError;

    fn project_linux() -> LayerContext {
        LayerContext::new(LayerOrigin::Project, TargetOs::Linux)
    }

    #[test]
    fn parses_valid_yaml_and_json_layers_into_same_config_layer() {
        let yaml = r#"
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
        let json = r#"{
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

        let from_yaml = parse_layer_str(yaml, ConfigFormat::Yaml, project_linux())
            .expect("valid yaml should parse");
        let from_json = parse_layer_str(json, ConfigFormat::Json, project_linux())
            .expect("valid json should parse");

        assert_eq!(from_yaml, from_json);
        assert_eq!(from_yaml.origin, LayerOrigin::Project);
        assert_eq!(from_yaml.defaults.strict, Some(true));
        assert_eq!(from_yaml.defaults.timeout_secs, Some(90));
        assert_eq!(
            from_yaml.flows.get("check"),
            Some(&FlowSpec {
                groups: vec![FlowGroup::Parallel(vec!["clippy".to_owned()])],
                diff_scoped: true,
            })
        );
        assert_eq!(
            from_yaml.shadow_rules,
            vec![ShadowRule {
                error_rule: "missing_docs".to_owned(),
                warning_rule: "dead_code".to_owned(),
            }]
        );
    }

    #[test]
    fn rejects_unknown_fields_and_unsupported_schema_version() {
        let unknown_field = r#"
schema_version: 1
mystery: true
"#;
        let wrong_version = r#"
schema_version: 2
"#;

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
        let yaml = r#"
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

        let layer = parse_layer_str(yaml, ConfigFormat::Yaml, project_linux())
            .expect("steps should parse");

        let fmt = &layer.steps["fmt"];
        assert_eq!(
            fmt.kind,
            Some(StepKind::Builtin {
                tool: "rustfmt".to_owned()
            })
        );
        assert_eq!(fmt.enabled, Some(false));
        assert_eq!(
            fmt.env,
            BTreeMap::from([
                ("KEEP".to_owned(), EnvPatch::Set("yes".to_owned())),
                ("DROP".to_owned(), EnvPatch::Remove),
            ])
        );
        assert_eq!(
            layer.steps["vet"].kind,
            Some(StepKind::Argv(vec!["cargo".to_owned(), "vet".to_owned()]))
        );
        assert_eq!(
            layer.steps["audit"].kind,
            Some(StepKind::Shell("cargo audit --deny warnings".to_owned()))
        );
    }
}
