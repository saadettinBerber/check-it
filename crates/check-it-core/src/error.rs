use std::fmt;

use crate::config::{LayerOrigin, StepKindFamily};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    StepKindChanged {
        step_id: String,
        previous: StepKindFamily,
        next: StepKindFamily,
        origin: LayerOrigin,
    },
    MissingStepKind {
        step_id: String,
        origin: LayerOrigin,
    },
    UnknownFlow {
        flow_name: String,
    },
    UnknownStep {
        flow_name: String,
        step_id: String,
    },
}

impl fmt::Display for CoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StepKindChanged {
                step_id,
                previous,
                next,
                origin,
            } => write!(
                formatter,
                "step '{step_id}' changed kind from {previous:?} to {next:?} in {origin:?}"
            ),
            Self::MissingStepKind { step_id, origin } => {
                write!(formatter, "step '{step_id}' is missing kind in {origin:?}")
            }
            Self::UnknownFlow { flow_name } => write!(formatter, "unknown flow '{flow_name}'"),
            Self::UnknownStep { flow_name, step_id } => {
                write!(
                    formatter,
                    "flow '{flow_name}' references unknown step '{step_id}'"
                )
            }
        }
    }
}

impl std::error::Error for CoreError {}
