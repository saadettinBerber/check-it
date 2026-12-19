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
        let bad_step_id = "schema_version: 1\nsteps:\n  \"bad/id\":\n    kind: builtin\n    tool: clippy\n";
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
