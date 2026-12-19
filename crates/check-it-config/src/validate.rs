use check_it_core::{FlowGroup, FlowSpec};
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

pub(crate) fn validate_schema_and_steps(raw: &RawLayer) -> Result<(), ConfigError> {
    if raw.schema_version != SCHEMA_VERSION {
        return Err(ConfigError::UnsupportedSchemaVersion {
            found: raw.schema_version,
            expected: SCHEMA_VERSION,
        });
    }
    for (step_id, step) in &raw.steps {
        validate_step(step_id, step)?;
    }
    Ok(())
}

fn validate_step(step_id: &str, step: &RawStep) -> Result<(), ConfigError> {
    let command = CommandFields::from_step(step);
    validate_step_identifier(step_id, step_id, "step id")?;
    validate_step_kind(step_id, step, command)?;
    validate_command(step_id, command)?;
    validate_optional_working_dir(step_id, step.working_dir.as_deref())?;
    validate_optional_requires(step_id, step.requires.as_deref())?;
    validate_os_blocks(step_id, step)
}

#[derive(Clone, Copy)]
struct CommandFields<'a> {
    argv: Option<&'a [String]>,
    shell: Option<&'a str>,
}

impl<'a> CommandFields<'a> {
    fn from_step(step: &'a RawStep) -> Self {
        Self {
            argv: step.argv.as_deref(),
            shell: step.shell.as_deref(),
        }
    }

    fn from_override(os_override: &'a RawOsOverride) -> Self {
        Self {
            argv: os_override.argv.as_deref(),
            shell: os_override.shell.as_deref(),
        }
    }

    fn has_any(self) -> bool {
        self.argv.is_some() || self.shell.is_some()
    }

    fn has_both(self) -> bool {
        self.argv.is_some() && self.shell.is_some()
    }
}

fn validate_step_kind(
    step_id: &str,
    step: &RawStep,
    command: CommandFields<'_>,
) -> Result<(), ConfigError> {
    match step.kind {
        Some(RawStepKindType::Builtin) => validate_builtin_step(step_id, step, command),
        Some(RawStepKindType::Custom) => validate_custom_step(step_id, step, command),
        None => validate_step_override(step_id, step, command),
    }
}

fn validate_builtin_step(
    step_id: &str,
    step: &RawStep,
    command: CommandFields<'_>,
) -> Result<(), ConfigError> {
    let Some(tool) = step.tool.as_deref() else {
        return Err(invalid_step(step_id, "builtin step requires 'tool'"));
    };
    validate_step_identifier(step_id, tool, "tool")?;
    if command.has_any() {
        return Err(invalid_step(
            step_id,
            "builtin step must not define 'argv' or 'shell'",
        ));
    }
    Ok(())
}

fn validate_custom_step(
    step_id: &str,
    step: &RawStep,
    command: CommandFields<'_>,
) -> Result<(), ConfigError> {
    if step.tool.is_some() {
        return Err(invalid_step(step_id, "custom step must not define 'tool'"));
    }
    if command.argv.is_some() == command.shell.is_some() {
        return Err(invalid_step(
            step_id,
            "custom step must define exactly one of 'argv' or 'shell'",
        ));
    }
    Ok(())
}

fn validate_step_override(
    step_id: &str,
    step: &RawStep,
    command: CommandFields<'_>,
) -> Result<(), ConfigError> {
    if step.tool.is_some() {
        return Err(invalid_step(
            step_id,
            "'tool' requires 'kind: builtin' in the same layer",
        ));
    }
    reject_both_commands(step_id, "step", command)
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
    let command = CommandFields::from_override(os_override);
    if base_kind == Some(RawStepKindType::Builtin) && command.has_any() {
        return Err(invalid_step(
            step_id,
            "builtin step os override must not define 'argv' or 'shell'",
        ));
    }
    reject_both_commands(step_id, "os override", command)?;
    validate_command(step_id, command)?;
    validate_optional_working_dir(step_id, os_override.working_dir.as_deref())?;
    validate_optional_requires(step_id, os_override.requires.as_deref())
}

fn reject_both_commands(
    step_id: &str,
    label: &str,
    command: CommandFields<'_>,
) -> Result<(), ConfigError> {
    if command.has_both() {
        return Err(invalid_step(
            step_id,
            &format!("{label} must not define both 'argv' and 'shell'"),
        ));
    }
    Ok(())
}

fn validate_command(step_id: &str, command: CommandFields<'_>) -> Result<(), ConfigError> {
    if let Some(items) = command.argv {
        validate_argv(step_id, items)?;
    }
    if let Some(cmd) = command.shell {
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
    matches!(raw.as_bytes(), [first, b':', ..] if first.is_ascii_alphabetic())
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
            &invalid_identifier_reason(label, value),
        ));
    }
    Ok(())
}

fn invalid_identifier_reason(label: &str, value: &str) -> String {
    format!("{label} '{value}' is empty or contains invalid characters")
}

fn is_valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '/' || ch == '\\' || ch.is_control())
}

pub(crate) fn validate_and_convert_flow(
    flow_name: &str,
    flow: RawFlow,
) -> Result<FlowSpec, ConfigError> {
    let diff_scoped = flow.diff_scoped.unwrap_or(true);
    let groups = flow_groups_from_raw(flow_name, flow)?;
    Ok(FlowSpec {
        groups,
        diff_scoped,
    })
}

fn flow_groups_from_raw(flow_name: &str, flow: RawFlow) -> Result<Vec<FlowGroup>, ConfigError> {
    match (flow.groups, flow.parallel, flow.serial) {
        (Some(items), None, None) => convert_validated_groups(flow_name, items),
        (None, Some(steps), None) => Ok(vec![build_validated_group(
            flow_name,
            steps,
            FlowGroup::Parallel,
        )?]),
        (None, None, Some(steps)) => Ok(vec![build_validated_group(
            flow_name,
            steps,
            FlowGroup::Serial,
        )?]),
        _ => Err(invalid_flow(
            flow_name,
            "specify exactly one of 'parallel', 'serial', or 'groups'",
        )),
    }
}

fn convert_validated_groups(
    flow_name: &str,
    groups: Vec<RawFlowGroup>,
) -> Result<Vec<FlowGroup>, ConfigError> {
    if groups.is_empty() {
        return Err(invalid_flow(flow_name, "'groups' must not be empty"));
    }
    groups
        .into_iter()
        .map(|group| match (group.parallel, group.serial) {
            (Some(steps), None) => build_validated_group(flow_name, steps, FlowGroup::Parallel),
            (None, Some(steps)) => build_validated_group(flow_name, steps, FlowGroup::Serial),
            _ => Err(invalid_flow(
                flow_name,
                "each flow group must specify exactly one of 'parallel' or 'serial'",
            )),
        })
        .collect()
}

fn build_validated_group(
    flow_name: &str,
    steps: Vec<String>,
    wrap: fn(Vec<String>) -> FlowGroup,
) -> Result<FlowGroup, ConfigError> {
    validate_flow_step_list(flow_name, &steps)?;
    Ok(wrap(steps))
}

fn validate_flow_step_list(flow_name: &str, steps: &[String]) -> Result<(), ConfigError> {
    if steps.is_empty() {
        return Err(invalid_flow(flow_name, "flow group must not be empty"));
    }
    for step_id in steps {
        if !is_valid_identifier(step_id) {
            return Err(invalid_flow(
                flow_name,
                &invalid_identifier_reason("step id", step_id),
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

    fn assert_invalid_step(yaml: &str, case: &str) {
        let err = parse_yaml(yaml);
        assert!(
            matches!(err, Err(ConfigError::InvalidStep { .. })),
            "expected {case} to be rejected, got {err:?}"
        );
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
            assert_invalid_step(&yaml, &format!("working_dir {dir:?}"));
        }
    }

    #[test]
    fn rejects_empty_argv_or_nul_byte_in_step_command() {
        let cases = [
            ("empty argv", "    kind: custom\n    argv: []\n"),
            (
                "empty argv program",
                "    kind: custom\n    argv: [\"\", \"arg\"]\n",
            ),
            (
                "NUL byte in argv",
                "    kind: custom\n    argv: [\"cargo\", \"a\\0b\"]\n",
            ),
            ("empty shell", "    kind: custom\n    shell: \"\"\n"),
            (
                "NUL byte in shell",
                "    kind: custom\n    shell: \"echo\\0bad\"\n",
            ),
        ];
        for (case, body) in cases {
            assert_invalid_step(&step_yaml(body), case);
        }
    }

    #[test]
    fn validates_inactive_os_blocks_and_step_kind_rules() {
        for (case, body) in invalid_step_kind_cases() {
            assert_invalid_step(&step_yaml(body), case);
        }
    }

    fn invalid_step_kind_cases() -> [(&'static str, &'static str); 4] {
        [
            (
                "inactive os argv on builtin step",
                "    kind: builtin\n    tool: clippy\n    os:\n      windows:\n        argv: [\"nope\"]\n",
            ),
            (
                "unsupported os key",
                "    kind: builtin\n    tool: clippy\n    os:\n      freebsd: {}\n",
            ),
            ("builtin step without tool", "    kind: builtin\n"),
            (
                "custom step with both argv and shell",
                "    kind: custom\n    argv: [\"a\"]\n    shell: \"b\"\n",
            ),
        ]
    }

    #[test]
    fn rejects_invalid_step_ids_and_requires_entries() {
        let bad_step_id =
            "schema_version: 1\nsteps:\n  \"bad/id\":\n    kind: builtin\n    tool: clippy\n";
        let bad_requires = step_yaml(
            "    kind: builtin\n    tool: clippy\n    requires: [\"cargo\", \"bad tool\"]\n",
        );
        assert_invalid_step(bad_step_id, "step id containing '/'");
        assert_invalid_step(&bad_requires, "requires entry containing whitespace");
    }
}
