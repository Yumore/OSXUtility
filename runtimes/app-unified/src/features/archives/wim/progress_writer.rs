use std::fs::File;
use std::io::{self, Write};

use super::super::ProgressTracker;

pub(super) struct WimProgressWriter<'a> {
    inner: &'a mut File,
    progress: &'a mut ProgressTracker,
    limit: u64,
    pub(super) written: u64,
}

impl<'a> WimProgressWriter<'a> {
    pub(super) fn new(inner: &'a mut File, progress: &'a mut ProgressTracker, limit: u64) -> Self {
        Self {
            inner,
            progress,
            limit,
            written: 0,
        }
    }
}

impl Write for WimProgressWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.progress
            .check_cancelled()
            .map_err(|error| io::Error::new(io::ErrorKind::Interrupted, error))?;
        if self
            .written
            .checked_add(bytes.len() as u64)
            .is_none_or(|total| total > self.limit)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "WIM file stream exceeds its previewed size",
            ));
        }
        let written = self.inner.write(bytes)?;
        self.written += written as u64;
        self.progress.advance(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
