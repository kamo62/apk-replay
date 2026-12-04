use std::collections::BTreeMap;
use std::rc::Rc;

use crate::binary::{bytes, table, u16, u32, uleb};
use crate::{Error, Result};

pub struct Dex {
    pub version: String,
    data: Vec<u8>,
    strings: Vec<Rc<str>>,
    types: Vec<u32>,
    protos: Vec<Proto>,
    methods: Vec<Method>,
    fields: Vec<Field>,
    classes: BTreeMap<u32, Class>,
    definitions: BTreeMap<usize, Definition>,
}

#[derive(PartialEq, Eq)]
struct Proto {
    return_type: u32,
    parameters: Vec<u32>,
}

pub struct Method {
    pub class: u32,
    pub name: u32,
    proto: u32,
}

pub struct Field {
    pub class: u32,
    pub ty: u32,
    pub name: u32,
}

struct Class {
    super_class: Option<u32>,
    methods: Vec<usize>,
}

struct Definition {
    access_flags: u32,
    offset: usize,
}

pub struct Code<'a> {
    pub registers: usize,
    pub incoming: usize,
    pub instructions: &'a [u8],
}

fn section(data: &[u8], header: usize, width: usize) -> Result<&[u8]> {
    let count = u32(data, header)? as usize;
    let offset = u32(data, header + 4)? as usize;
    if count > 65_536 {
        return Err(Error::unsupported("DEX table exceeds 65,536 entries"));
    }
    if count != 0 && offset < 0x70 {
        return Err(Error::malformed("DEX table overlaps header"));
    }
    table(data, offset, count, width)
}

fn lookup<T>(entries: &[T], id: u32) -> Result<&T> {
    entries
        .get(id as usize)
        .ok_or_else(|| Error::malformed(format!("invalid DEX table index {id}")))
}

impl Dex {
    pub fn parse(data: Vec<u8>) -> Result<Self> {
        let magic = bytes(&data, 0, 8)?;
        if &magic[..4] != b"dex\n" || magic[7] != 0 {
            return Err(Error::malformed("classes.dex is missing DEX magic"));
        }
        let version = String::from_utf8_lossy(&magic[4..7]).into_owned();
        if version != "035" {
            return Err(Error::unsupported(format!(
                "DEX version {version}; expected 035"
            )));
        }
        if u32(&data, 32)? as usize != data.len() || u32(&data, 36)? != 0x70 {
            return Err(Error::malformed("inconsistent DEX header size"));
        }
        if u32(&data, 40)? != 0x1234_5678 {
            return Err(Error::unsupported("DEX byte order is not little-endian"));
        }
        let mut strings = Vec::new();
        let mut allocated = 0;
        let mut interned = BTreeMap::new();
        for entry in section(&data, 56, 4)?.chunks_exact(4) {
            let at = u32(entry, 0)? as usize;
            let string = if let Some(string) = interned.get(&at) {
                Rc::clone(string)
            } else {
                let value = read_string(&data, at)?;
                allocated += value.len();
                if allocated > 8 * 1024 * 1024 {
                    return Err(Error::unsupported("DEX string table exceeds 8 MiB"));
                }
                let string: Rc<str> = Rc::from(value);
                interned.insert(at, Rc::clone(&string));
                string
            };
            strings.push(string);
        }
        let mut types = Vec::new();
        for entry in section(&data, 64, 4)?.chunks_exact(4) {
            let string = u32(entry, 0)?;
            if lookup(&strings, string)?.len() > 512 {
                return Err(Error::unsupported("DEX type descriptor exceeds 512 bytes"));
            }
            types.push(string);
        }
        let mut protos = Vec::new();
        let mut total_params = 0usize;
        for entry in section(&data, 72, 12)?.chunks_exact(12) {
            let return_type = u32(entry, 4)?;
            lookup(&types, return_type)?;
            let offset = u32(entry, 8)? as usize;
            let mut parameters = Vec::new();
            if offset != 0 {
                let count = u32(&data, offset)? as usize;
                if count > 256 || total_params + count > 65_536 {
                    return Err(Error::unsupported(
                        "DEX parameter count exceeds prototype limit",
                    ));
                }
                total_params += count;
                for param in table(&data, offset + 4, count, 2)?.chunks_exact(2) {
                    let ty = u32::from(u16(param, 0)?);
                    lookup(&types, ty)?;
                    parameters.push(ty);
                }
            }
            protos.push(Proto {
                return_type,
                parameters,
            });
        }

        let mut fields = Vec::new();
        for entry in section(&data, 80, 8)?.chunks_exact(8) {
            let class = u32::from(u16(entry, 0)?);
            let ty = u32::from(u16(entry, 2)?);
            let name = u32(entry, 4)?;
            lookup(&types, class)?;
            lookup(&types, ty)?;
            lookup(&strings, name)?;
            fields.push(Field { class, ty, name });
        }
        let mut methods = Vec::new();
        for entry in section(&data, 88, 8)?.chunks_exact(8) {
            let class = u32::from(u16(entry, 0)?);
            let proto = u32::from(u16(entry, 2)?);
            let name = u32(entry, 4)?;
            lookup(&types, class)?;
            lookup(&protos, proto)?;
            lookup(&strings, name)?;
            methods.push(Method { class, name, proto });
        }
        let mut classes = BTreeMap::new();
        let mut definitions = BTreeMap::new();
        for entry in section(&data, 96, 32)?.chunks_exact(32) {
            let id = u32(entry, 0)?;
            let super_id = u32(entry, 8)?;
            lookup(&types, id)?;
            let super_class = if super_id == u32::MAX {
                None
            } else {
                lookup(&types, super_id)?;
                Some(super_id)
            };
            let offset = u32(entry, 24)? as usize;
            if classes.contains_key(&id) {
                return Err(Error::malformed("duplicate DEX class definition"));
            }
            let mut class = Class {
                super_class,
                methods: Vec::new(),
            };
            if offset != 0 {
                let mut pos = offset;
                let static_fields = uleb(&data, &mut pos)? as usize;
                let instance_fields = uleb(&data, &mut pos)? as usize;
                let direct_methods = uleb(&data, &mut pos)? as usize;
                let virtual_methods = uleb(&data, &mut pos)? as usize;
                if static_fields.saturating_add(instance_fields) > fields.len()
                    || direct_methods.saturating_add(virtual_methods) > methods.len()
                {
                    return Err(Error::malformed("invalid DEX class member counts"));
                }
                for count in [static_fields, instance_fields] {
                    let mut index = 0u32;
                    for _ in 0..count {
                        index = index
                            .checked_add(uleb(&data, &mut pos)?)
                            .ok_or_else(|| Error::malformed("DEX field index overflow"))?;
                        if lookup(&fields, index)?.class != id {
                            return Err(Error::malformed("DEX class field owner mismatch"));
                        }
                        uleb(&data, &mut pos)?;
                    }
                }
                for count in [direct_methods, virtual_methods] {
                    let mut index = 0u32;
                    for _ in 0..count {
                        index = index
                            .checked_add(uleb(&data, &mut pos)?)
                            .ok_or_else(|| Error::malformed("DEX method index overflow"))?;
                        let access_flags = uleb(&data, &mut pos)?;
                        let offset = uleb(&data, &mut pos)? as usize;
                        if lookup(&methods, index)?.class != id {
                            return Err(Error::malformed("DEX class method owner mismatch"));
                        }
                        let index = index as usize;
                        if definitions
                            .insert(
                                index,
                                Definition {
                                    access_flags,
                                    offset,
                                },
                            )
                            .is_some()
                        {
                            return Err(Error::malformed("duplicate DEX method definition"));
                        }
                        class.methods.push(index);
                    }
                }
            }
            classes.insert(id, class);
        }
        Ok(Self {
            version,
            data,
            strings,
            types,
            protos,
            methods,
            fields,
            classes,
            definitions,
        })
    }

    pub fn text(&self, id: u32) -> Result<Rc<str>> {
        lookup(&self.strings, id).map(Rc::clone)
    }

    pub fn field(&self, id: u16) -> Result<&Field> {
        lookup(&self.fields, u32::from(id))
    }

    pub fn method(&self, id: usize) -> Result<&Method> {
        lookup(&self.methods, id as u32)
    }

    pub fn defined_class(&self, name: &str) -> Option<u32> {
        self.classes
            .keys()
            .copied()
            .find(|&id| self.type_name(id) == name)
    }

    pub fn is_defined(&self, id: u32) -> bool {
        self.classes.contains_key(&id)
    }

    pub fn type_id(&self, name: &str) -> Result<u32> {
        self.types
            .iter()
            .position(|&id| self.strings[id as usize].as_ref() == name)
            .map(|id| id as u32)
            .ok_or_else(|| Error::malformed(format!("DEX is missing type {name}")))
    }

    pub fn type_name(&self, id: u32) -> &str {
        // All table-owned type IDs and their string references are checked while parsing.
        &self.strings[self.types[id as usize] as usize]
    }

    pub fn check_type(&self, id: u16) -> Result<u32> {
        let id = u32::from(id);
        lookup(&self.types, id)?;
        Ok(id)
    }

    pub fn has_class_initialiser(&self, id: u32) -> bool {
        self.find(id, "<clinit>", "()V", true).is_some()
    }

    pub fn inherits(&self, mut id: u32, name: &str) -> bool {
        // Bound walks even if corrupt input has a cycle in the hierarchy.
        for _ in 0..64 {
            if self.type_name(id) == name {
                return true;
            }
            let Some(parent) = self.classes.get(&id).and_then(|c| c.super_class) else {
                break;
            };
            id = parent;
        }
        false
    }

    pub fn find(&self, class: u32, name: &str, descriptor: &str, is_static: bool) -> Option<usize> {
        self.classes
            .get(&class)?
            .methods
            .iter()
            .copied()
            .find(|&i| {
                let method = &self.methods[i];
                let flags = self.definitions[&i].access_flags;
                ((flags & 8) != 0) == is_static
                    && self.strings[method.name as usize].as_ref() == name
                    && self.descriptor(method) == descriptor
            })
    }

    pub fn resolve_virtual(&self, mut class: u32, reference: &Method) -> Option<usize> {
        for _ in 0..64 {
            let def = self.classes.get(&class)?;
            if let Some(id) = def.methods.iter().copied().find(|&i| {
                let candidate = &self.methods[i];
                (self.definitions[&i].access_flags & 8) == 0
                    && candidate.name == reference.name
                    && self.protos[candidate.proto as usize]
                        == self.protos[reference.proto as usize]
            }) {
                return Some(id);
            }
            class = def.super_class?;
        }
        None
    }

    pub fn is_static(&self, id: usize) -> Option<bool> {
        self.definitions.get(&id).map(|d| d.access_flags & 8 != 0)
    }

    pub fn descriptor(&self, method: &Method) -> String {
        let proto = &self.protos[method.proto as usize];
        let mut descriptor = String::from("(");
        for p in &proto.parameters {
            descriptor.push_str(self.type_name(*p));
        }
        descriptor.push(')');
        descriptor.push_str(self.type_name(proto.return_type));
        descriptor
    }

    pub fn signature(&self, method: &Method) -> String {
        format!(
            "{}->{}{}",
            self.type_name(method.class),
            self.strings[method.name as usize],
            self.descriptor(method)
        )
    }

    pub fn code(&self, id: usize) -> Result<Code<'_>> {
        let definition = self
            .definitions
            .get(&id)
            .ok_or_else(|| Error::unsupported("no DEX body for method"))?;
        let at = definition.offset;
        if at == 0 {
            return Err(Error::unsupported("native or abstract DEX method"));
        }
        bytes(&self.data, at, 16)?;
        let registers = u16(&self.data, at)? as usize;
        let incoming = u16(&self.data, at + 2)? as usize;
        if registers < incoming || registers > 256 {
            return Err(Error::unsupported(
                "DEX method register count outside runtime profile",
            ));
        }
        if u16(&self.data, at + 6)? != 0 {
            return Err(Error::unsupported("DEX try/catch regions"));
        }
        let instructions = table(&self.data, at + 16, u32(&self.data, at + 12)? as usize, 2)?;
        Ok(Code {
            registers,
            incoming,
            instructions,
        })
    }
}

fn read_string(data: &[u8], mut at: usize) -> Result<String> {
    let chars = uleb(data, &mut at)? as usize;
    if chars > 65_536 {
        return Err(Error::unsupported("DEX string exceeds 65,536 UTF-16 units"));
    }
    let mut units = Vec::with_capacity(chars);
    for _ in 0..chars {
        let first = bytes(data, at, 1)?[0];
        at += 1;
        let value = match first {
            1..=0x7f => u16::from(first),
            0xc0..=0xdf => {
                let next = continuation(data, &mut at)?;
                let value = (u16::from(first & 0x1f) << 6) | next;
                if value != 0 && value < 0x80 {
                    return Err(Error::malformed("overlong DEX modified UTF-8 sequence"));
                }
                value
            }
            0xe0..=0xef => {
                let second = continuation(data, &mut at)?;
                let third = continuation(data, &mut at)?;
                let value = (u16::from(first & 0x0f) << 12) | (second << 6) | third;
                if value < 0x800 {
                    return Err(Error::malformed("overlong DEX modified UTF-8 sequence"));
                }
                value
            }
            _ => return Err(Error::malformed("invalid DEX modified UTF-8 sequence")),
        };
        units.push(value);
    }
    if bytes(data, at, 1)?[0] != 0 {
        return Err(Error::malformed("DEX string size is inconsistent"));
    }
    String::from_utf16(&units)
        .map_err(|_| Error::unsupported("DEX string has unpaired UTF-16 surrogate"))
}

fn continuation(data: &[u8], at: &mut usize) -> Result<u16> {
    let next = bytes(data, *at, 1)?[0];
    *at += 1;
    if next & 0xc0 != 0x80 {
        return Err(Error::malformed(
            "invalid DEX modified UTF-8 continuation byte",
        ));
    }
    Ok(u16::from(next & 0x3f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apk, vm::Machine, ErrorKind};

    #[test]
    fn unsupported_instruction_reports_its_dex_method_and_offset() {
        let fixture = include_bytes!("../web/fixtures/counter.apk");
        let (_, bytes) = apk::unpack(fixture).unwrap();
        let mut dex = Dex::parse(bytes).unwrap();
        let class = dex
            .defined_class("Ldev/apkreplay/CounterActivity;")
            .unwrap();
        let probe = dex.find(class, "probe", "()I", true).unwrap();
        let first_instruction = dex.definitions[&probe].offset + 16;
        dex.data[first_instruction] = 0xff;

        let error = Machine::probe(&dex, class).unwrap_err();

        assert_eq!(error.kind, ErrorKind::Unsupported);
        assert!(error
            .message
            .contains("Ldev/apkreplay/CounterActivity;->probe()I"));
        assert!(error.message.contains("opcode 0xff at code unit 0"));
    }
}
