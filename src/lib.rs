pub mod cli;
mod criteria;
#[cfg(test)]
mod criteria_tests;
mod detail;
mod diff_view;
#[cfg(test)]
mod diff_view_tests;
pub mod domain;
pub mod error;
pub mod git;
pub mod graph;
mod history_table;
pub mod plain;
mod scope;
#[cfg(test)]
mod scope_tests;
mod snapshot;
mod terminal;
mod viewport;
#[cfg(test)]
mod viewport_tests;
mod worker;
#[cfg(test)]
mod worker_tests;
