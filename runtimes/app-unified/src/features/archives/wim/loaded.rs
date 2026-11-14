use std::fs::File;

use burnout_wim::{Blob, Header};

use super::plan::Plan;

pub(super) struct LoadedWim {
    pub(super) file: File,
    pub(super) header: Header,
    pub(super) blobs: Vec<Blob>,
    pub(super) plan: Plan,
}
