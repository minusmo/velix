//! Integration tests for every action a user can perform in Velix.
//!
//! * `catalog.rs` lists the actions.
//! * `harness.rs` drives the real editor and logs which actions were really performed.
//! * `coverage.rs` fails if an action has no test, or if a key that is not in the catalog
//!   does something.

mod catalog;
mod coverage;
mod explorer;
mod harness;
mod cursors;
mod disk;
mod edits;
mod ex;
mod insert;
mod lsp;
mod motions;
mod motions_ast;
mod operators;
mod options;
mod pickers;
mod registers;
mod search;
mod terminal;
mod update;
mod view;
mod visual;
mod visual_common;
