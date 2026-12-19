use check_it_platform::TargetOs;

use crate::error::ConfigError;
use crate::schema::{
    RawFlow, RawFlowGroup, RawLayer, RawOsOverride, RawStep, RawStepKindType, SCHEMA_VERSION,
};

const VALID_OS_KEYS: [&str; 3] = [
    TargetOs::Linux.config_key(),
    TargetOs::MacOs.config_key(),
    TargetOs::Windows.config_key(),
];

pub(crate) fn validate_raw_layer(raw: &RawLayer) -> Result<(), ConfigError> {
    if raw.schema_version != SCHEMA_VERSION {
        return Err(ConfigError::UnsupportedSchemaVersion {
            found: raw.schema_version,
            expected: SCHEMA_VERSION,
        });
    }
    for (step_id, step) in &raw.steps {
        validate_step(step_id, step)?;
    }
    for (flow_name, flow) in &raw.flows {
        validate_flow(flow_name, flow)?;
    }
    Ok(())
}

fn validate_step(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    validate_step_identifier(step_id, step_id, "step id")?;
    validate_step_kind(step_id, step)?;
    validate_command(step_id, step.argv.as_deref(), step.shell.as_deref())?;
    validate_optional_working_dir(step_id, step.working_dir.as_deref())?;
    validate_optional_requires(step_id, step.requires.as_deref())?;
    validate_os_blocks(step_id, step)
}

fn validate_step_kind(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    match step.kind {
        Some(RawStepKindType::Builtin) => validate_builtin_step(step_id, step),
        Some(RawStepKindType::Custom) => validate_custom_step(step_id, step),
        None => validate_step_override(step_id, step),
    }
}

fn validate_builtin_step(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    let Some(tool) = step.tool.as_deref() else {
        return Err(invalid_step(step_id, "builtin step requires 'tool'"));
    };
    validate_step_identifier(step_id, tool, "tool")?;
    if step.argv.is_some() || step.shell.is_some() {
        return Err(invalid_step(
            step_id,
            "builtin step must not define 'argv' or 'shell'",
        ));
    }
    Ok(())
}

fn validate_custom_step(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    if step.tool.is_some() {
        return Err(invalid_step(step_id, "custom step must not define 'tool'"));
    }
    if step.argv.is_some() == step.shell.is_some() {
        return Err(invalid_step(
            step_id,
            "custom step must define exactly one of 'argv' or 'shell'",
        ));
    }
    Ok(())
}

fn validate_step_override(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    if step.tool.is_some() {
        return Err(invalid_step(
            step_id,
            "'tool' requires 'kind: builtin' in the same layer",
        ));
    }
    if step.argv.is_some() && step.shell.is_some() {
        return Err(invalid_step(
            step_id,
            "step must not define both 'argv' and 'shell'",
        ));
    }
    Ok(())
}

fn validate_os_blocks(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    for (os_key, os_override) in &step.os {
        if !VALID_OS_KEYS.contains(&os_key.as_str()) {
            return Err(invalid_step(
                step_id,
                &format!("unsupported os key '{os_key}'"),
            ));
        }
        validate_os_override(step_id, step.kind, os_override)?;
    }
    Ok(())
}

fn validate_os_override(
    step_id: &str,
    base_kind: Option<RawStepKindType>,
    os_override: &RawOsOverride,
) -> Result<(), ConfigError> {
    let has_command = os_override.argv.is_some() || os_override.shell.is_some();
    if base_kind == Some(RawStepKindType::Builtin) && has_command {
        return Err(invalid_step(
            step_id,
            "builtin step os override must not define 'argv' or 'shell'",
        ));
    }
    if os_override.argv.is_some() && os_override.shell.is_some() {
        return Err(invalid_step(
            step_id,
            "os override must not define both 'argv' and 'shell'",
        ));
    }
    validate_command(
        step_id,
        os_override.argv.as_deref(),
        os_override.shell.as_deref(),
    )?;
    validate_optional_working_dir(step_id, os_override.working_dir.as_deref())?;
    validate_optional_requires(step_id, os_override.requires.as_deref())
}

fn validate_command(
    step_id: &str,
    argv: Option<&[String]>,
    shell: Option<&str>,
) -> Result<(), ConfigError> {
    if let Some(items) = argv {
        validate_argv(step_id, items)?;
    }
    if let Some(cmd) = shell {
        validate_shell(step_id, cmd)?;
    }
    Ok(())
}

fn validate_argv(step_id: &str, argv: &[String]) -> Result<(), ConfigError> {
    let Some(first) = argv.first() else {
        return Err(invalid_step(step_id, "'argv' must not be empty"));
    };
    if first.is_empty() {
        return Err(invalid_step(
            step_id,
            "first element of 'argv' must not be empty",
        ));
    }
    if argv.iter().any(|item| item.contains('\0')) {
        return Err(invalid_step(
            step_id,
            "'argv' elements must not contain NUL bytes",
        ));
    }
    Ok(())
}

fn validate_shell(step_id: &str, shell: &str) -> Result<(), ConfigError> {
    if shell.is_empty() {
        return Err(invalid_step(step_id, "'shell' must not be empty"));
    }
    if shell.contains('\0') {
        return Err(invalid_step(step_id, "'shell' must not contain NUL bytes"));
    }
    Ok(())
}

fn validate_optional_working_dir(step_id: &str, dir: Option<&str>) -> Result<(), ConfigError> {
    let Some(raw) = dir else {
        return Ok(());
    };
    if raw.is_empty() || raw.contains('\0') {
        return Err(invalid_step(
            step_id,
            "'working_dir' must be non-empty and contain no NUL bytes",
        ));
    }
    if is_disallowed_working_dir(raw) {
        return Err(invalid_step(
            step_id,
            &format!("'working_dir' '{raw}' must be a relative path without '..'"),
        ));
    }
    Ok(())
}

fn is_disallowed_working_dir(raw: &str) -> bool {
    raw.starts_with('/')
        || raw.starts_with('\\')
        || has_windows_drive_prefix(raw)
        || raw.split(['/', '\\']).any(|segment| segment == "..")
}

fn has_windows_drive_prefix(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn validate_optional_requires(step_id: &str, items: Option<&[String]>) -> Result<(), ConfigError> {
    let Some(requires) = items else {
        return Ok(());
    };
    for tool in requires {
        validate_step_identifier(step_id, tool, "requires entry")?;
    }
    Ok(())
}

fn validate_step_identifier(step_id: &str, value: &str, label: &str) -> Result<(), ConfigError> {
    if !is_valid_identifier(value) {
        return Err(invalid_step(
            step_id,
            &format!("{label} '{value}' is empty or contains invalid characters"),
        ));
    }
    Ok(())
}

fn is_valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '/' || ch == '\\' || ch.is_control())
}

fn validate_flow(flow_name: &str, flow: &RawFlow) -> Result<(), ConfigError> {
    match (
        flow.groups.as_deref(),
        flow.parallel.as_deref(),
        flow.serial.as_deref(),
    ) {
        (Some(groups), None, None) => validate_flow_groups(flow_name, groups),
        (None, Some(steps), None) | (None, None, Some(steps)) => {
            validate_flow_step_list(flow_name, steps)
        }
        _ => Err(invalid_flow(
            flow_name,
            "specify exactly one of 'parallel', 'serial', or 'groups'",
        )),
    }
}

fn validate_flow_groups(flow_name: &str, groups: &[RawFlowGroup]) -> Result<(), ConfigError> {
    if groups.is_empty() {
        return Err(invalid_flow(flow_name, "'groups' must not be empty"));
    }
    for group in groups {
        match (group.parallel.as_deref(), group.serial.as_deref()) {
            (Some(steps), None) | (None, Some(steps)) => {
                validate_flow_step_list(flow_name, steps)?;
            }
            _ => {
                return Err(invalid_flow(
                    flow_name,
                    "each flow group must specify exactly one of 'parallel' or 'serial'",
                ));
            }
        }
    }
    Ok(())
}

fn validate_flow_step_list(flow_name: &str, steps: &[String]) -> Result<(), ConfigError> {
    if steps.is_empty() {
        return Err(invalid_flow(flow_name, "flow group must not be empty"));
    }
    for step_id in steps {
        if !is_valid_identifier(step_id) {
            return Err(invalid_flow(
                flow_name,
                &format!("step id '{step_id}' is empty or contains invalid characters"),
            ));
        }
    }
    Ok(())
}

fn invalid_step(step_id: &str, reason: &str) -> ConfigError {
    ConfigError::InvalidStep {
        step_id: step_id.to_owned(),
        reason: reason.to_owned(),
    }
}

fn invalid_flow(flow_name: &str, reason: &str) -> ConfigError {
    ConfigError::InvalidFlow {
        flow_name: flow_name.to_owned(),
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use check_it_core::LayerOrigin;
    use check_it_platform::TargetOs;

    use crate::error::ConfigError;
    use crate::schema::{ConfigFormat, LayerContext, parse_layer_str};

    fn parse_yaml(yaml: &str) -> Result<check_it_core::ConfigLayer, ConfigError> {
        let context = LayerContext::new(LayerOrigin::Project, TargetOs::Linux);
        parse_layer_str(yaml, ConfigFormat::Yaml, context)
    }

    fn step_yaml(body: &str) -> String {
        format!("schema_version: 1\nsteps:\n  check:\n{body}")
    }

    #[test]
    fn rejects_absolute_and_parent_escaping_working_dir() {
        let invalid_dirs = [
            "/etc",
            "\\windows",
            "C:\\repo",
            "C:rel",
            "../outside",
            "sub/../up",
            "",
        ];
        for dir in invalid_dirs {
            let yaml = step_yaml(&format!(
                "    kind: builtin\n    tool: clippy\n    working_dir: {dir:?}\n"
            ));
            let err = parse_yaml(&yaml);
            assert!(
                matches!(err, Err(ConfigError::InvalidStep { .. })),
                "expected working_dir {dir:?} to be rejected, got {err:?}"
            );
        }
    }

    #[test]
    fn rejects_empty_argv_or_nul_byte_in_step_command() {
        let cases = [
            "    kind: custom\n    argv: []\n",
            "    kind: custom\n    argv: [\"\", \"arg\"]\n",
            "    kind: custom\n    argv: [\"cargo\", \"a\\0b\"]\n",
            "    kind: custom\n    shell: \"\"\n",
            "    kind: custom\n    shell: \"echo\\0bad\"\n",
        ];
        for body in cases {
            let err = parse_yaml(&step_yaml(body));
            assert!(
                matches!(err, Err(ConfigError::InvalidStep { .. })),
                "expected command body {body:?} to be rejected, got {err:?}"
            );
        }
    }

    #[test]
    fn validates_inactive_os_blocks_and_step_kind_rules() {
        let bad_inactive_os = step_yaml(
            "    kind: builtin\n    tool: clippy\n    os:\n      windows:\n        argv: [\"nope\"]\n",
        );
        let bad_os_key =
            step_yaml("    kind: builtin\n    tool: clippy\n    os:\n      freebsd: {}\n");
        let missing_tool = step_yaml("    kind: builtin\n");
        let both_commands = step_yaml("    kind: custom\n    argv: [\"a\"]\n    shell: \"b\"\n");
        for yaml in [bad_inactive_os, bad_os_key, missing_tool, both_commands] {
            let err = parse_yaml(&yaml);
            assert!(
                matches!(err, Err(ConfigError::InvalidStep { .. })),
                "expected invalid step error for {yaml:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_step_ids_and_requires_entries() {
        let bad_step_id =
            "schema_version: 1\nsteps:\n  \"bad/id\":\n    kind: builtin\n    tool: clippy\n";
        let bad_requires = step_yaml(
            "    kind: builtin\n    tool: clippy\n    requires: [\"cargo\", \"bad tool\"]\n",
        );
        assert!(matches!(
            parse_yaml(bad_step_id),
            Err(ConfigError::InvalidStep { .. })
        ));
        assert!(matches!(
            parse_yaml(&bad_requires),
            Err(ConfigError::InvalidStep { .. })
        ));
    }
}
