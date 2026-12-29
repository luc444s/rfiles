//! Optional modal navigation. Parsing never allocates on ordinary keypresses.
pub(crate) mod commands;
mod keymap;
pub(crate) mod config;
mod motion;
mod parser;

pub(crate) use motion::destination;
pub(crate) use parser::{Action, Mode, Vim};
pub(crate) use keymap::{conventional_key, horizontal_arrow_motion};
