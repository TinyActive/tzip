use crate::error::{ArchiveError, Result};
use crate::format::Codec;
use crate::options::CompressionLevel;
use std::io::{self, BufReader, Read, Write};

pub(crate) fn decoder<'a, R: Read + 'a>(codec: Codec, r: R) -> Result<Box<dyn Read + 'a>> {
    Ok(match codec {
        Codec::None => Box::new(r),
        Codec::Gzip => Box::new(flate2::read::MultiGzDecoder::new(BufReader::with_capacity(64 * 1024, r))),
        Codec::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(BufReader::with_capacity(64 * 1024, r))),
        Codec::Xz => Box::new(liblzma::read::XzDecoder::new_multi_decoder(BufReader::with_capacity(64 * 1024, r))),
        Codec::Zstd => Box::new(zstd::stream::read::Decoder::new(r).map_err(|e| ArchiveError::io("cannot initialise zstd decoder", e))?),
    })
}

pub(crate) enum Encoder<W: Write> {
    None(W),
    Gzip(flate2::write::GzEncoder<W>),
    Bzip2(bzip2::write::BzEncoder<W>),
    Xz(liblzma::write::XzEncoder<W>),
    Zstd(zstd::stream::write::Encoder<'static, W>),
}

impl<W: Write> Encoder<W> {
    pub fn new(codec: Codec, level: CompressionLevel, w: W) -> Result<Self> {
        let l = level.for_codec(codec)?;
        Ok(match codec {
            Codec::None => Self::None(w),
            Codec::Gzip => Self::Gzip(flate2::write::GzEncoder::new(w, flate2::Compression::new(l as u32))),
            Codec::Bzip2 => Self::Bzip2(bzip2::write::BzEncoder::new(w, bzip2::Compression::new(l as u32))),
            Codec::Xz => Self::Xz(liblzma::write::XzEncoder::new(w, l as u32)),
            Codec::Zstd => {
                let init = |e| ArchiveError::io("cannot initialise zstd encoder", e);
                let mut enc = zstd::stream::write::Encoder::new(w, l).map_err(init)?;
                enc.include_checksum(true).map_err(init)?;
                Self::Zstd(enc)
            }
        })
    }

    pub fn finish(self) -> io::Result<W> {
        match self {
            Self::None(w) => Ok(w),
            Self::Gzip(e) => e.finish(),
            Self::Bzip2(e) => e.finish(),
            Self::Xz(e) => e.finish(),
            Self::Zstd(e) => e.finish(),
        }
    }
}

impl<W: Write> Write for Encoder<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::None(w) => w.write(buf),
            Self::Gzip(w) => w.write(buf),
            Self::Bzip2(w) => w.write(buf),
            Self::Xz(w) => w.write(buf),
            Self::Zstd(w) => w.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::None(w) => w.flush(),
            Self::Gzip(w) => w.flush(),
            Self::Bzip2(w) => w.flush(),
            Self::Xz(w) => w.flush(),
            Self::Zstd(w) => w.flush(),
        }
    }
}
