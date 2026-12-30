//! Recursive search UI integration: bar state, virtual view mapping and the
//! lifecycle of the on-demand recursive worker. Matching lives in `rsearch`.

use crate::fs::Entry;
use rfiles::rsearch;
use crate::state::*;
use crate::view::{self, ViewMode};
use crate::gui::App;
use rgui_core::Rect;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

mod bar;
mod geometry;
mod keys;
mod recursive;
mod universal;
mod virtual_view;
#[cfg(test)]
mod tests;
pub(crate) use geometry::*;
