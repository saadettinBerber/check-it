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
    InvalidLineRange {
        start: usize,
        end: usize,
    },
    InvalidLine {
        line: usize,
    },
    InvalidPath {
        path: String,
    },
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StepKindChanged {
                step_id,
                previous,
                next,
                origin,
            } => fmt_kind_change(f, step_id, (*previous, *next, *origin)),
            Self::MissingStepKind { step_id, origin } => {
                write!(f, "step '{step_id}' is missing kind in {origin:?}")
            }
            Self::UnknownFlow { flow_name } => write!(f, "unknown flow '{flow_name}'"),
            Self::UnknownStep { flow_name, step_id } => {
                write!(f, "flow '{flow_name}' references unknown step '{step_id}'")
            }
            Self::InvalidLineRange { start, end } => {
                write!(f, "invalid line range {start}..={end}")
            }
            Self::InvalidLine { line } => write!(f, "invalid line number {line}"),
            Self::InvalidPath { path } => write!(f, "invalid path '{path}'"),
        }
    }
}

fn fmt_kind_change(
    f: &mut fmt::Formatter<'_>,
    step_id: &str,
    details: (StepKindFamily, StepKindFamily, LayerOrigin),
) -> fmt::Result {
    let (previous, next, origin) = details;
    write!(
        f,
        "step '{step_id}' changed kind from {previous:?} to {next:?} in {origin:?}"
    )
}

impl std::error::Error for CoreError {}
