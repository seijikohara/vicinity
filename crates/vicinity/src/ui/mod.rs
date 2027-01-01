//! The window and its parts.

mod commands;
mod dialogs;
mod drawing;
mod elements;
mod notices;
mod pages;
mod palette;
mod repeats;
mod shell;
mod sidebar;
mod table;
#[cfg(test)]
mod testing;
mod title_bar;
#[cfg(test)]
mod voiceover_tests;

pub use shell::{Page, Shell};
