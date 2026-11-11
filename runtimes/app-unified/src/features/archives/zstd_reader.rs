use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use std::io::{self, BufRead, BufReader, Read};

const ZSTD_INPUT_BUFFER_SIZE: usize = 32 * 1024;
const MAX_ZSTD_OUTPUT_BYTES: u64 = 100 * 1024 * 1024 * 1024;

pub(crate) struct ZstdStreamReader<R: Read> {
    source: BufReader<R>,
    decoder: FrameDecoder,
    cancel: Option<crate::archives::CancellationToken>,
    output_bytes: u64,
    saw_frame: bool,
    finished: bool,
}

impl<R: Read> ZstdStreamReader<R> {
    pub(crate) fn new(
        source: R,
        max_window_size: u64,
        cancel: Option<crate::archives::CancellationToken>,
    ) -> io::Result<Self> {
        let mut decoder = FrameDecoder::new();
        decoder.set_max_window_size(max_window_size);
        let mut reader = Self {
            source: BufReader::with_capacity(ZSTD_INPUT_BUFFER_SIZE, source),
            decoder,
            cancel,
            output_bytes: 0,
            saw_frame: false,
            finished: false,
        };
        reader.finished = !reader.reset_until_frame()?;
        if reader.finished && !reader.saw_frame {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Zstandard stream contains no frames",
            ));
        }
        Ok(reader)
    }

    fn reset_until_frame(&mut self) -> io::Result<bool> {
        loop {
            self.check_cancelled()?;
            if self.source.fill_buf()?.is_empty() {
                return Ok(false);
            }
            match self.decoder.reset(&mut self.source) {
                Ok(()) => {
                    self.saw_frame = true;
                    return Ok(true);
                }
                Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                    length,
                    ..
                })) => {
                    self.saw_frame = true;
                    self.skip_exact(u64::from(length))?;
                }
                Err(error) => return Err(invalid_data(error)),
            }
        }
    }

    fn skip_exact(&mut self, mut remaining: u64) -> io::Result<()> {
        let mut buffer = [0_u8; ZSTD_INPUT_BUFFER_SIZE];
        while remaining > 0 {
            self.check_cancelled()?;
            let limit = remaining.min(buffer.len() as u64) as usize;
            let read = self.source.read(&mut buffer[..limit])?;
            if read == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated Zstandard skippable frame",
                ));
            }
            remaining -= read as u64;
        }
        Ok(())
    }

    fn check_cancelled(&self) -> io::Result<()> {
        if self
            .cancel
            .as_ref()
            .is_some_and(|token| token.is_cancelled())
        {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "cancelled by user",
            ))
        } else {
            Ok(())
        }
    }

    fn verify_frame_checksum(&self) -> io::Result<()> {
        if let Some(expected) = self.decoder.get_checksum_from_data() {
            let actual = self.decoder.get_calculated_checksum().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Zstandard checksum calculation is unavailable",
                )
            })?;
            if expected != actual {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Zstandard content checksum mismatch",
                ));
            }
        }
        Ok(())
    }
}

impl<R: Read> Read for ZstdStreamReader<R> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.finished {
            return Ok(0);
        }
        loop {
            self.check_cancelled()?;
            if self.decoder.can_collect() > 0 {
                let read = self.decoder.read(output)?;
                if read > 0 {
                    self.output_bytes = self
                        .output_bytes
                        .checked_add(read as u64)
                        .filter(|total| *total <= MAX_ZSTD_OUTPUT_BYTES)
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Zstandard stream exceeded 100 GiB",
                            )
                        })?;
                    return Ok(read);
                }
            }
            if self.decoder.is_finished() {
                self.verify_frame_checksum()?;
                self.finished = !self.reset_until_frame()?;
                if self.finished {
                    return Ok(0);
                }
                continue;
            }
            self.decoder
                .decode_blocks(&mut self.source, BlockDecodingStrategy::UptoBlocks(1))
                .map_err(invalid_data)?;
        }
    }
}

fn invalid_data(error: FrameDecoderError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
