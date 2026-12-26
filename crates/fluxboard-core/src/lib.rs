//! Ядро Fluxboard: модель документа (`document`) и операции (`ops`).
//!
//! Ядро — источник истины. Интерфейс и ИИ-модель меняют документ одним и тем
//! же списком операций через [`ops::Session`].

pub mod document;
pub mod ops;

pub use document::{
    Document, DocumentError, Edge, EdgeId, Endpoint, Group, GroupId, Node, NodeId, Overrides,
    Position, Props, Scenario, ScenarioId, Size, Value,
};
pub use ops::{Applied, Change, Op, OpError, Session};
