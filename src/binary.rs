use crate::{Error, Result};

pub fn bytes(data: &[u8], offset: usize, count: usize) -> Result<&[u8]> {
    offset
        .checked_add(count)
        .and_then(|end| data.get(offset..end))
        .ok_or_else(|| Error::malformed(format!("truncated data at byte {offset}")))
}

pub fn u16(data: &[u8], offset: usize) -> Result<u16> {
    let value = bytes(data, offset, 2)?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

pub fn u32(data: &[u8], offset: usize) -> Result<u32> {
    let value = bytes(data, offset, 4)?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

pub fn uleb(data: &[u8], pos: &mut usize) -> Result<u32> {
    let mut result = 0;
    for shift in (0..=28).step_by(7) {
        let byte = bytes(data, *pos, 1)?[0];
        *pos += 1;
        if shift == 28 && byte & 0xf0 != 0 {
            break;
        }
        result |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    Err(Error::malformed("ULEB128 value exceeds 32 bits"))
}

pub fn table(data: &[u8], offset: usize, count: usize, width: usize) -> Result<&[u8]> {
    let length = count
        .checked_mul(width)
        .ok_or_else(|| Error::malformed("table size overflow"))?;
    bytes(data, offset, length)
}
