// TrueType and CFF OpenType store the PostScript name as name ID 6.
pub fn postscript_name(bytes: &[u8]) -> Option<String> {
    if !matches!(bytes.get(..4)?, b"\0\x01\0\0" | b"OTTO") {
        return None;
    }
    let tables = usize::from(u16be(bytes, 4)?);
    let directory = bytes.get(12..12 + tables * 16)?;
    let header = directory
        .as_chunks::<16>()
        .0
        .iter()
        .find(|table| &table[..4] == b"name")?;
    let offset = u32be(header, 8)? as usize;
    let size = u32be(header, 12)? as usize;
    let table = bytes.get(offset..offset.checked_add(size)?)?;
    let count = usize::from(u16be(table, 2)?);
    let strings = usize::from(u16be(table, 4)?);
    let records = table.get(6..6 + count * 12)?;
    if strings < 6 + records.len() {
        return None;
    }

    let mut fallback = None;
    for record in records.as_chunks::<12>().0 {
        if u16be(record, 6)? != 6 {
            continue;
        }
        let platform = u16be(record, 0)?;
        let size = usize::from(u16be(record, 8)?);
        let start = strings + usize::from(u16be(record, 10)?);
        let Some(raw) = table.get(start..start + size) else {
            continue;
        };
        let name = match platform {
            0 | 3 if raw.len().is_multiple_of(2) => {
                let code_units = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_be_bytes);
                char::decode_utf16(code_units)
                    .collect::<Result<String, _>>()
                    .ok()
            }
            1 if raw.is_ascii() => std::str::from_utf8(raw).ok().map(str::to_owned),
            _ => None,
        };
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            continue;
        };
        if platform == 3 {
            return Some(name);
        }
        if fallback.is_none() {
            fallback = Some(name);
        }
    }
    fallback
}

fn u16be(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn u32be(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}
