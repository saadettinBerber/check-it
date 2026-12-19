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
        if let Some(result) = self.fmt_config(f) {
            return result;
        }
        if let Some(result) = self.fmt_plan(f) {
            return result;
        }
        self.fmt_location(f)
    }
}

impl CoreError {
    fn fmt_config(&self, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
        match self {
            Self::StepKindChanged {
                step_id,
                previous,
                next,
                origin,
            } => Some(write!(
                f,
                "step '{step_id}' changed kind from {previous:?} to {next:?} in {origin:?}"
            )),
            Self::MissingStepKind { step_id, origin } => {
                Some(write!(f, "step '{step_id}' is missing kind in {origin:?}"))
            }
            _ => None,
        }
    }

    fn fmt_plan(&self, f: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
        match self {
            Self::UnknownFlow { flow_name } => Some(write!(f, "unknown flow '{flow_name}'")),
            Self::UnknownStep { flow_name, step_id } => Some(write!(
                f,
                "flow '{flow_name}' references unknown step '{step_id}'"
            )),
            _ => None,
        }
    }

    fn fmt_location(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLineRange { start, end } => {
                write!(f, "invalid line range {start}..={end}")
            }
            Self::InvalidLine { line } => write!(f, "invalid line number {line}"),
            Self::InvalidPath { path } => write!(f, "invalid path '{path}'"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for CoreError {}
