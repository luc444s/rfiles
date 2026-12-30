use crate::fs::{self, Entry, LoadResult, Place, PlaceKind, SortKey};
use crate::wake::{WakeReader, WakeWriter};
use rfiles::rsearch::{FuzzyMatcher, Ranked, RecursiveCorpus};
use crate::theme::Theme;
use rgui_core::{Color, Rect};
use rgui_draw::font::Strike;
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::PathBuf,
    sync::{
        atomic::AtomicBool,
        mpsc::{Receiver, Sender},
        Arc,
    },
    time::Instant,
};

mod palette;
mod paths;
mod layout;
mod layout_metrics;
mod types;
mod menus;
mod menu_entries;
mod dialogs;
mod drag;
mod files;
#[cfg(test)]
mod tests_layout;
#[cfg(test)]
mod tests_interaction;
#[cfg(test)]
mod tests_misc;

pub(crate) use palette::*;
pub(crate) use paths::*;
pub(crate) use layout::*;
pub(crate) use types::*;
pub(crate) use menus::*;
pub(crate) use menu_entries::*;
pub(crate) use dialogs::*;
pub(crate) use drag::*;
pub(crate) use files::*;
