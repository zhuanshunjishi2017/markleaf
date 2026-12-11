use std::str;

use flate2::{Decompress, FlushDecompress, Status};

pub const MAX_ENTRY: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub struct InvalidArchive;

#[derive(Debug)]
pub struct Archive<'a> {
    pub entries: Vec<Entry<'a>>,
}

#[derive(Debug)]
pub struct Entry<'a> {
    pub name: String,
    method: u16,
    crc: u32,
    expected_size: usize,
    compressed: &'a [u8],
    overlaps_directory: bool,
}

impl<'a> Archive<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, InvalidArchive> {
        parse(bytes).ok_or(InvalidArchive)
    }
}

fn u16le(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn u32le(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn zip32(bytes: &[u8], offset: usize) -> Option<usize> {
    let value = u32le(bytes, offset)?;
    (value != u32::MAX).then_some(value as usize)
}

fn parse(bytes: &[u8]) -> Option<Archive<'_>> {
    let last = bytes.len().checked_sub(22)?;
    let first = last.saturating_sub(u16::MAX as usize);
    let end = (first..=last).rev().find(|&offset| {
        bytes.get(offset..offset + 4) == Some(b"PK\x05\x06")
            && u16le(bytes, offset + 20)
                .is_some_and(|n| offset + 22 + usize::from(n) == bytes.len())
    })?;
    let trailer = &bytes[end..];
    let count = u16le(trailer, 10)?;
    if u32le(trailer, 4)? != 0 || u16le(trailer, 8)? != count || count == u16::MAX {
        return None;
    }
    // The supported archives are small single-volume ZIPs, without ZIP64.
    let offset = zip32(trailer, 16)?;
    let directory_size = zip32(trailer, 12)?;
    let directory = bytes.get(offset..offset.checked_add(directory_size)?)?;
    if offset.checked_add(directory_size)? > end {
        return None;
    }

    let mut records = directory;
    let mut entries = Vec::with_capacity(count.into());
    for _ in 0..count {
        let record = records.get(..46)?;
        if &record[..4] != b"PK\x01\x02" || u16le(record, 34)? != 0 {
            return None;
        }
        let flags = u16le(record, 8)?;
        if flags & 0x41 != 0 {
            return None;
        }
        let method = u16le(record, 10)?;
        let crc = u32le(record, 16)?;
        let compressed_size = zip32(record, 20)?;
        let expected_size = zip32(record, 24)?;
        let name_length = usize::from(u16le(record, 28)?);
        let extras = usize::from(u16le(record, 30)?) + usize::from(u16le(record, 32)?);
        let name_bytes = records.get(46..46 + name_length)?;
        let name = decode_name(name_bytes, flags & 0x800 != 0)?;
        records = records.get(46 + name_length + extras..)?;
        let local_offset = zip32(record, 42)?;
        let local = bytes.get(local_offset..offset)?;
        if local.get(..4)? != b"PK\x03\x04"
            || u16le(local, 6)? != flags
            || u16le(local, 8)? != method
        {
            return None;
        }
        let local_name_len = usize::from(u16le(local, 26)?);
        if local.get(30..30 + local_name_len)? != name_bytes {
            return None;
        }
        let start = local_offset + 30 + local_name_len + usize::from(u16le(local, 28)?);
        let stop = start.checked_add(compressed_size)?;
        let compressed = bytes.get(start..stop)?;
        entries.push(Entry {
            name,
            method,
            crc,
            expected_size,
            compressed,
            overlaps_directory: start > offset || stop > offset,
        });
    }
    records.is_empty().then_some(Archive { entries })
}

fn decode_name(raw: &[u8], utf8: bool) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    match str::from_utf8(raw) {
        Ok(name) => Some(name.into()),
        Err(_) if !utf8 => encoding_rs::GB18030
            .decode_without_bom_handling_and_without_replacement(raw)
            .map(std::borrow::Cow::into_owned),
        Err(_) => None,
    }
}

impl Entry<'_> {
    pub fn extract(&self) -> Result<Vec<u8>, InvalidArchive> {
        if self.name.ends_with('/') || self.overlaps_directory || self.expected_size > MAX_ENTRY {
            return Err(InvalidArchive);
        }
        let bytes = match self.method {
            0 if self.compressed.len() == self.expected_size => self.compressed.to_vec(),
            8 => {
                let mut decoder = Decompress::new(false);
                let mut output = vec![0; self.expected_size + 1];
                let status = decoder
                    .decompress(self.compressed, &mut output, FlushDecompress::Finish)
                    .map_err(|_| InvalidArchive)?;
                if status != Status::StreamEnd
                    || decoder.total_out() != self.expected_size as u64
                    || decoder.total_in() != self.compressed.len() as u64
                {
                    return Err(InvalidArchive);
                }
                output.truncate(self.expected_size);
                output
            }
            _ => return Err(InvalidArchive),
        };
        if crc32fast::hash(&bytes) != self.crc {
            return Err(InvalidArchive);
        }
        Ok(bytes)
    }
}
