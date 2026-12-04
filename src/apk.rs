use crate::binary::{bytes, u16, u32};
use crate::{Error, Result};

pub const MAX_APK: usize = 16 * 1024 * 1024;
const MAX_FILE: usize = 8 * 1024 * 1024;
const LOCAL_HEADER: u32 = 0x04034b50;
const CENTRAL_HEADER: u32 = 0x02014b50;
const END_HEADER: u32 = 0x06054b50;

pub fn unpack(data: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    if data.len() > MAX_APK {
        return Err(Error::unsupported("APK exceeds 16 MiB"));
    }
    let footer = data
        .len()
        .checked_sub(22)
        .and_then(|last| {
            (last.saturating_sub(65_535)..=last).rev().find(|&at| {
                u32(data, at) == Ok(END_HEADER)
                    && u16(data, at + 20)
                        .is_ok_and(|length| at + 22 + usize::from(length) == data.len())
            })
        })
        .ok_or_else(|| Error::malformed("missing APK ZIP directory footer"))?;
    if u16(data, footer + 4)? != 0 || u16(data, footer + 6)? != 0 {
        return Err(Error::unsupported("multi-disk ZIP APK"));
    }
    let count = u16(data, footer + 10)? as usize;
    if count == 65_535 || u16(data, footer + 8)? as usize != count {
        return Err(Error::unsupported("ZIP64 or split archive"));
    }
    let size = u32(data, footer + 12)? as usize;
    let start = u32(data, footer + 16)? as usize;
    let directory = bytes(&data[..footer], start, size)?;
    let mut pos = 0;
    let mut manifest = None;
    let mut dex = None;
    for _ in 0..count {
        let header = bytes(directory, pos, 46)?;
        if u32(header, 0)? != CENTRAL_HEADER {
            return Err(Error::malformed("invalid APK ZIP directory entry"));
        }
        let name_len = usize::from(u16(header, 28)?);
        let extra_len = usize::from(u16(header, 30)?);
        let comment_len = usize::from(u16(header, 32)?);
        let name = bytes(directory, pos + 46, name_len)?;
        let slot = match name {
            b"AndroidManifest.xml" => Some(&mut manifest),
            b"classes.dex" => Some(&mut dex),
            _ if name.starts_with(b"lib/") && name.ends_with(b".so") => {
                return Err(Error::unsupported("APK contains native libraries"));
            }
            _ if name.starts_with(b"classes")
                && name.ends_with(b".dex")
                && !name.contains(&b'/') =>
            {
                return Err(Error::unsupported("APK contains multiple DEX files"));
            }
            _ => None,
        };
        if let Some(slot) = slot {
            if slot.is_some() {
                return Err(Error::malformed("duplicate APK ZIP entry"));
            }
            *slot = Some(extract(&data[..start], header, name)?);
        }
        let len = 46 + name_len + extra_len + comment_len;
        bytes(directory, pos, len)?;
        pos += len;
    }
    if pos != directory.len() {
        return Err(Error::malformed("inconsistent APK ZIP directory size"));
    }
    Ok((
        manifest.ok_or_else(|| Error::malformed("APK lacks AndroidManifest.xml"))?,
        dex.ok_or_else(|| Error::malformed("APK lacks classes.dex"))?,
    ))
}

fn extract(data: &[u8], central: &[u8], name: &[u8]) -> Result<Vec<u8>> {
    let flags = u16(central, 8)?;
    if flags & 1 != 0 || u16(central, 34)? != 0 {
        return Err(Error::unsupported("encrypted or split archive entry"));
    }
    let method = u16(central, 10)?;
    let checksum = u32(central, 16)?;
    let compressed = u32(central, 20)? as usize;
    let length = u32(central, 24)? as usize;
    if length > MAX_FILE {
        return Err(Error::unsupported("manifest or DEX entry exceeds 8 MiB"));
    }
    let offset = u32(central, 42)? as usize;
    let local = bytes(data, offset, 30)?;
    let local_name_len = usize::from(u16(local, 26)?);
    let local_extra_len = usize::from(u16(local, 28)?);
    if u32(local, 0)? != LOCAL_HEADER
        || flags != u16(local, 6)?
        || method != u16(local, 8)?
        || bytes(data, offset + 30, local_name_len)? != name
    {
        return Err(Error::malformed("APK ZIP headers disagree"));
    }
    let content = bytes(
        data,
        offset + 30 + local_name_len + local_extra_len,
        compressed,
    )?;
    let value = match method {
        0 if compressed == length => content.to_vec(),
        0 => {
            return Err(Error::malformed(
                "stored APK ZIP entry has inconsistent length",
            ))
        }
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(content, length)
            .map_err(|_| Error::malformed("invalid or oversized compressed APK entry"))?,
        _ => {
            return Err(Error::unsupported(format!(
                "APK ZIP compression method {method}"
            )))
        }
    };
    if value.len() != length || crc32fast::hash(&value) != checksum {
        return Err(Error::malformed("APK entry size or checksum mismatch"));
    }
    Ok(value)
}
