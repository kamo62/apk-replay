use crate::binary::{bytes, table, u16, u32};
use crate::{Error, Result};

const XML: u16 = 0x0003;
const STRINGS: u16 = 0x0001;
const START: u16 = 0x0102;
const END: u16 = 0x0103;
const NO_STRING: u32 = u32::MAX;
const ANDROID: &str = "http://schemas.android.com/apk/res/android";

pub struct Manifest {
    pub package: String,
    pub launcher: String,
}

pub fn parse(data: &[u8]) -> Result<Manifest> {
    if u16(data, 0)? != XML || u16(data, 2)? != 8 || u32(data, 4)? as usize != data.len() {
        return Err(Error::malformed(
            "expected a compiled Android binary XML manifest",
        ));
    }
    let mut pool = None;
    let mut elements: Vec<String> = Vec::new();
    let mut root_seen = false;
    let mut package = None;
    let mut launcher = None;
    let mut activity = None;
    let mut filter = (false, false);
    let mut pos = 8;
    while pos < data.len() {
        let kind = u16(data, pos)?;
        let header = u16(data, pos + 2)? as usize;
        let size = u32(data, pos + 4)? as usize;
        if header < 8 || size < header {
            return Err(Error::malformed("invalid binary XML chunk size"));
        }
        let chunk = bytes(data, pos, size)?;
        match kind {
            STRINGS if pool.is_none() => pool = Some(StringPool::new(chunk, header)?),
            STRINGS => return Err(Error::malformed("duplicate binary XML string pool")),
            START => {
                let string_pool = pool
                    .as_ref()
                    .ok_or_else(|| Error::malformed("missing string pool"))?;
                let node = bytes(chunk, header, size - header)?;
                let name = string_pool.get(u32(node, 4)?)?;
                let attribute = |namespace, name| attribute(node, string_pool, namespace, name);
                let parent = elements.last().map(String::as_str);
                match (parent, name.as_str()) {
                    (None, "manifest") if !root_seen => {
                        root_seen = true;
                        package = attribute(None, "package")?;
                        if attribute(None, "split")?.is_some() {
                            return Err(Error::unsupported("split APK manifest"));
                        }
                    }
                    (None, _) => return Err(Error::malformed("invalid binary XML root")),
                    (Some("manifest"), "application")
                        if attribute(Some(ANDROID), "name")?.is_some() =>
                    {
                        return Err(Error::unsupported("manifest declares a custom Application"));
                    }
                    (Some("application"), "provider") => {
                        return Err(Error::unsupported("manifest declares a content provider"));
                    }
                    (Some("application"), "activity") => {
                        activity = attribute(Some(ANDROID), "name")?
                    }
                    (Some("application"), "activity-alias") => {
                        return Err(Error::unsupported("manifest declares an activity alias"));
                    }
                    (Some("activity"), "intent-filter") => filter = (false, false),
                    (Some("intent-filter"), "action") => {
                        filter.0 |= attribute(Some(ANDROID), "name")?.as_deref()
                            == Some("android.intent.action.MAIN");
                    }
                    (Some("intent-filter"), "category") => {
                        filter.1 |= attribute(Some(ANDROID), "name")?.as_deref()
                            == Some("android.intent.category.LAUNCHER");
                    }
                    _ => {}
                }
                if elements.len() == 64 {
                    return Err(Error::unsupported("manifest exceeds 64 element levels"));
                }
                elements.push(name);
            }
            END => {
                let string_pool = pool
                    .as_ref()
                    .ok_or_else(|| Error::malformed("missing string pool"))?;
                let name = string_pool.get(u32(chunk, header + 4)?)?;
                if elements.pop().as_ref() != Some(&name) {
                    return Err(Error::malformed("unbalanced binary XML elements"));
                }
                if name == "intent-filter"
                    && filter.0
                    && filter.1
                    && elements.last().is_some_and(|p| p == "activity")
                {
                    let candidate = activity
                        .as_ref()
                        .ok_or_else(|| Error::malformed("missing launcher activity name"))?;
                    if launcher
                        .as_ref()
                        .is_some_and(|current| current != candidate)
                    {
                        return Err(Error::unsupported(
                            "manifest has multiple launcher activities",
                        ));
                    }
                    launcher = Some(candidate.clone());
                    filter = (false, false);
                }
                if name == "activity" {
                    activity = None;
                }
            }
            _ => {}
        }
        pos += size;
    }
    if !elements.is_empty() {
        return Err(Error::malformed("unclosed binary XML elements"));
    }
    let package = package
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Error::malformed("missing application package"))?;
    let name = launcher
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Error::unsupported("no MAIN/LAUNCHER activity"))?;
    let launcher = if name.starts_with('.') {
        format!("{package}{name}")
    } else if name.contains('.') {
        name
    } else {
        format!("{package}.{name}")
    };
    Ok(Manifest { package, launcher })
}

fn attribute(
    node: &[u8],
    pool: &StringPool<'_>,
    namespace: Option<&str>,
    name: &str,
) -> Result<Option<String>> {
    let offset = u16(node, 8)? as usize;
    let width = u16(node, 10)? as usize;
    let count = u16(node, 12)? as usize;
    if offset < 20 || width < 20 {
        return Err(Error::malformed("invalid manifest attribute table"));
    }
    for entry in table(node, offset, count, width)?.chunks_exact(width) {
        if pool.get(u32(entry, 4)?)? != name {
            continue;
        }
        let namespace_idx = u32(entry, 0)?;
        let actual = if namespace_idx == NO_STRING {
            None
        } else {
            Some(pool.get(namespace_idx)?)
        };
        if actual.as_deref() != namespace {
            continue;
        }
        let raw = u32(entry, 8)?;
        if raw != NO_STRING {
            return pool.get(raw).map(Some);
        }
        if entry[15] == 3 {
            return pool.get(u32(entry, 16)?).map(Some);
        }
        return Err(Error::unsupported(format!(
            "manifest attribute {name} is not a literal string"
        )));
    }
    Ok(None)
}

struct StringPool<'a> {
    offsets: &'a [u8],
    strings: &'a [u8],
    utf8: bool,
}

impl<'a> StringPool<'a> {
    fn new(chunk: &'a [u8], header: usize) -> Result<Self> {
        if header < 28 {
            return Err(Error::malformed("truncated binary XML string pool header"));
        }
        let offset = u32(chunk, 20)? as usize;
        let strings = chunk
            .get(offset..)
            .ok_or_else(|| Error::malformed("invalid binary XML string pool offset"))?;
        let offsets = table(chunk, header, u32(chunk, 8)? as usize, 4)?;
        Ok(Self {
            offsets,
            strings,
            utf8: u32(chunk, 16)? & 0x100 != 0,
        })
    }

    fn get(&self, id: u32) -> Result<String> {
        let entry = (id as usize)
            .checked_mul(4)
            .ok_or_else(|| Error::malformed("invalid string index"))?;
        let at = u32(self.offsets, entry)? as usize;
        let value = self
            .strings
            .get(at..)
            .ok_or_else(|| Error::malformed("invalid binary XML string address"))?;
        if self.utf8 {
            let (_, skip) = length8(value, 0)?;
            let (length, width) = length8(value, skip)?;
            if length > 4096 {
                return Err(Error::unsupported("manifest string exceeds 4096 bytes"));
            }
            let text = bytes(value, skip + width, length + 1)?;
            if text[length] != 0 {
                return Err(Error::malformed("binary XML string lacks terminator"));
            }
            return String::from_utf8(text[..length].to_vec())
                .map_err(|_| Error::malformed("invalid manifest UTF-8"));
        }
        let first = u16(value, 0)?;
        let (length, width) = if first & 0x8000 == 0 {
            (first as usize, 2)
        } else {
            (
                (((first & 0x7fff) as usize) << 16) | u16(value, 2)? as usize,
                4,
            )
        };
        if length > 4096 {
            return Err(Error::unsupported(
                "manifest string exceeds 4096 UTF-16 units",
            ));
        }
        let chars = table(value, width, length, 2)?;
        if u16(value, width + chars.len())? != 0 {
            return Err(Error::malformed("binary XML string lacks terminator"));
        }
        String::from_utf16(
            &chars
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        )
        .map_err(|_| Error::malformed("invalid manifest UTF-16"))
    }
}

fn length8(data: &[u8], offset: usize) -> Result<(usize, usize)> {
    let first = bytes(data, offset, 1)?[0];
    if first & 0x80 == 0 {
        Ok((first as usize, 1))
    } else {
        Ok((
            ((first & 0x7f) as usize) << 8 | bytes(data, offset + 1, 1)?[0] as usize,
            2,
        ))
    }
}
