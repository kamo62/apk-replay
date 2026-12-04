use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::{json, Value as Json};

use crate::binary::u16;
use crate::dex::{Dex, Method};
use crate::{Error, Result};

const ACTIVITY: &str = "Landroid/app/Activity;";
const BUTTON: &str = "Landroid/widget/Button;";
const TEXT_VIEW: &str = "Landroid/widget/TextView;";
const LINEAR_LAYOUT: &str = "Landroid/widget/LinearLayout;";
const HANDLER: &str = "Landroid/os/Handler;";
const PREFS: &str = "Landroid/content/SharedPreferences;";
const EDITOR: &str = "Landroid/content/SharedPreferences$Editor;";

type IntEntries = BTreeMap<Rc<str>, i32>;
type Preferences = BTreeMap<Rc<str>, IntEntries>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Uninitialised,
    Null,
    Int(i32),
    Long(i64),
    WideHigh,
    Text(Rc<str>),
    Ref(usize),
}

impl Value {
    fn integer(&self) -> Result<i32> {
        match self {
            Self::Int(value) => Ok(*value),
            _ => Err(Error::execution("expected an integer register value")),
        }
    }

    fn reference(&self) -> Result<usize> {
        match self {
            Self::Ref(id) => Ok(*id),
            _ => Err(Error::execution("expected a non-null object")),
        }
    }

    fn is_ref(&self) -> bool {
        matches!(
            self,
            Self::Null | Self::Ref(_) | Self::Text(_) | Self::Int(0)
        )
    }

    fn text(&self, limit: usize) -> Result<Rc<str>> {
        match self {
            Self::Text(value) if value.len() <= limit => Ok(Rc::clone(value)),
            _ => Err(Error::unsupported(format!(
                "expected a string of at most {limit} bytes"
            ))),
        }
    }

    fn equals(&self, other: &Self) -> bool {
        self == other
            || matches!(
                (self, other),
                (Self::Null, Self::Int(0)) | (Self::Int(0), Self::Null)
            )
    }
}

#[derive(Clone)]
struct Object {
    class: u32,
    fields: BTreeMap<u16, Value>,
    text: Option<Rc<str>>,
    parent: Option<usize>,
    children: Vec<usize>,
    click: Option<usize>,
    handle: Handle,
}

#[derive(Clone)]
enum Handle {
    Ordinary,
    Preferences(Rc<str>),
    Editor { scope: Rc<str>, staged: IntEntries },
}

#[derive(Clone, Default)]
pub struct Machine {
    heap: Vec<Object>,
    root: Option<usize>,
    remaining: usize,
    now_ms: u64,
    next_timer: u64,
    timers: BTreeMap<(u64, u64), usize>,
    prefs: Preferences,
}

type Return = Option<Value>;

impl Machine {
    pub fn probe(dex: &Dex, class: u32) -> Result<i32> {
        let method = dex
            .find(class, "probe", "()I", true)
            .ok_or_else(|| Error::unsupported("launcher lacks static int probe()"))?;
        let mut machine = Self {
            remaining: 100_000,
            ..Self::default()
        };
        machine
            .execute(dex, method, Vec::new(), 0)?
            .ok_or_else(|| Error::execution("probe returned void"))?
            .integer()
    }

    pub fn launch(dex: &Dex, class: u32, previous: Option<&Self>) -> Result<Self> {
        if !dex.inherits(class, ACTIVITY) {
            return Err(Error::unsupported("launcher does not extend Activity"));
        }
        for callback in ["onStart", "onResume", "onPostResume"] {
            if dex.find(class, callback, "()V", false).is_some() {
                return Err(Error::unsupported(format!("launcher overrides {callback}")));
            }
        }
        let constructor = dex
            .find(class, "<init>", "()V", false)
            .ok_or_else(|| Error::unsupported("launcher has no zero-argument constructor"))?;
        let create = dex
            .find(class, "onCreate", "(Landroid/os/Bundle;)V", false)
            .ok_or_else(|| Error::unsupported("launcher lacks onCreate(Bundle)"))?;
        let mut machine = Self {
            remaining: 100_000,
            ..Self::default()
        };
        if let Some(previous) = previous {
            machine.now_ms = previous.now_ms;
            machine.prefs = previous.prefs.clone();
        }
        let instance = machine.allocate(dex, class)?;
        machine.execute(dex, constructor, vec![instance.clone()], 0)?;
        machine.execute(dex, create, vec![instance, Value::Null], 0)?;
        if machine.root.is_none() {
            return Err(Error::unsupported(
                "onCreate did not attach a supported view",
            ));
        }
        Ok(machine)
    }

    pub fn tap(&mut self, dex: &Dex) -> Result<()> {
        let mut buttons = self.visible(dex).into_iter().filter(|&id| {
            dex.type_name(self.heap[id].class) == BUTTON && self.heap[id].click.is_some()
        });
        let button = buttons
            .next()
            .ok_or_else(|| Error::state("there is no visible button with a listener"))?;
        if buttons.next().is_some() {
            return Err(Error::unsupported(
                "tap requires exactly one visible button with a listener",
            ));
        }
        let listener = self.heap[button].click.expect("filtered by presence");
        let method = dex
            .find(
                self.heap[listener].class,
                "onClick",
                "(Landroid/view/View;)V",
                false,
            )
            .ok_or_else(|| Error::unsupported("listener lacks onClick(View)"))?;
        self.remaining = 100_000;
        self.execute(
            dex,
            method,
            vec![Value::Ref(listener), Value::Ref(button)],
            0,
        )?;
        Ok(())
    }

    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    pub fn pending(&self) -> usize {
        self.timers.len()
    }

    pub fn advance(&mut self, dex: &Dex, elapsed_ms: u32) -> Result<()> {
        let end = self
            .now_ms
            .checked_add(u64::from(elapsed_ms))
            .ok_or_else(|| Error::execution("virtual clock overflow"))?;
        self.remaining = 100_000;
        while self
            .timers
            .first_key_value()
            .is_some_and(|(&(due, _), _)| due <= end)
        {
            let ((due, _), callback) = self.timers.pop_first().expect("checked pending callback");
            self.now_ms = due;
            let method = dex
                .find(self.heap[callback].class, "run", "()V", false)
                .ok_or_else(|| Error::unsupported("scheduled callback lacks Runnable.run()"))?;
            self.execute(dex, method, vec![Value::Ref(callback)], 0)?;
        }
        self.now_ms = end;
        Ok(())
    }

    pub fn views(&self, dex: &Dex) -> Vec<Json> {
        self.visible(dex)
            .into_iter()
            .map(|id| {
                let object = &self.heap[id];
                let role = if dex.type_name(object.class) == BUTTON {
                    "button"
                } else {
                    "text"
                };
                json!({
                    "id": id,
                    "role": role,
                    "text": object.text.as_deref().unwrap_or(""),
                    "clickable": object.click.is_some()
                })
            })
            .collect()
    }

    fn visible(&self, dex: &Dex) -> Vec<usize> {
        let mut widgets = Vec::new();
        let mut stack: Vec<usize> = self.root.into_iter().collect();
        while let Some(id) = stack.pop() {
            let object = &self.heap[id];
            if matches!(dex.type_name(object.class), BUTTON | TEXT_VIEW) {
                widgets.push(id);
            }
            stack.extend(object.children.iter().rev());
        }
        widgets
    }

    fn allocate(&mut self, dex: &Dex, class: u32) -> Result<Value> {
        if dex.has_class_initialiser(class) {
            return Err(Error::unsupported("DEX class initialisers"));
        }
        if !matches!(
            dex.type_name(class),
            BUTTON | TEXT_VIEW | LINEAR_LAYOUT | HANDLER | "Ljava/lang/Object;"
        ) && !dex.is_defined(class)
        {
            return Err(Error::unsupported(format!(
                "new-instance {}",
                dex.type_name(class)
            )));
        }
        self.allocate_object(class, Handle::Ordinary)
    }

    fn allocate_object(&mut self, class: u32, handle: Handle) -> Result<Value> {
        if self.heap.len() >= 256 {
            return Err(Error::execution("object budget exceeded"));
        }
        let id = self.heap.len();
        self.heap.push(Object {
            class,
            fields: BTreeMap::new(),
            text: None,
            parent: None,
            children: Vec::new(),
            click: None,
            handle,
        });
        Ok(Value::Ref(id))
    }

    fn execute(&mut self, dex: &Dex, id: usize, args: Vec<Value>, depth: usize) -> Result<Return> {
        let method = dex.method(id)?;
        self.execute_body(dex, id, args, depth)
            .map_err(|error| error.context(&dex.signature(method)))
    }

    fn execute_body(
        &mut self,
        dex: &Dex,
        id: usize,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<Return> {
        if depth >= 32 {
            return Err(Error::execution("call stack budget exceeded"));
        }
        if dex.has_class_initialiser(dex.method(id)?.class) {
            return Err(Error::unsupported("DEX class initialisers"));
        }
        let code = dex.code(id)?;
        if args.len() != code.incoming {
            return Err(Error::malformed("call argument/register count mismatch"));
        }
        let mut reg = vec![Value::Uninitialised; code.registers - code.incoming];
        reg.extend(args);
        let mut pc = 0usize;
        let mut pending = None;
        while pc < code.instructions.len() / 2 {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| Error::execution("instruction budget exceeded"))?;
            let first = u16(code.instructions, pc * 2)?;
            let opcode = first as u8;
            let aa = (first >> 8) as usize;
            let a = aa & 15;
            let b = aa >> 4;
            let get = |delta| u16(code.instructions, (pc + delta) * 2);
            let mut width = 1;
            if opcode != 0x0a && opcode != 0x0c {
                pending = None;
            }
            match opcode {
                0x00 if first == 0 => {}
                0x01 | 0x07 => {
                    let value = read(&reg, b)?.clone();
                    write(&mut reg, a, value)?;
                }
                0x02 | 0x08 => {
                    width = 2;
                    let value = read(&reg, get(1)? as usize)?.clone();
                    write(&mut reg, aa, value)?;
                }
                0x03 | 0x09 => {
                    width = 3;
                    let value = read(&reg, get(2)? as usize)?.clone();
                    write(&mut reg, get(1)? as usize, value)?;
                }
                0x04..=0x06 => {
                    let (dest, source) = match opcode {
                        0x04 => (a, b),
                        0x05 => {
                            width = 2;
                            (aa, get(1)? as usize)
                        }
                        _ => {
                            width = 3;
                            (get(1)? as usize, get(2)? as usize)
                        }
                    };
                    let value = read_wide(read(&reg, source)?, read(&reg, source + 1)?)?;
                    write_wide(&mut reg, dest, value)?;
                }
                0x0a | 0x0c => {
                    let value = pending
                        .take()
                        .ok_or_else(|| Error::malformed("move-result without a previous result"))?;
                    if (opcode == 0x0a && !matches!(value, Value::Int(_)))
                        || (opcode == 0x0c && !value.is_ref())
                    {
                        return Err(Error::execution(
                            "move-result type disagrees with returned value",
                        ));
                    }
                    write(&mut reg, aa, value)?;
                }
                0x0e => return Ok(None),
                0x0f | 0x11 => {
                    let value = read(&reg, aa)?;
                    if (opcode == 0x0f && !matches!(value, Value::Int(_)))
                        || (opcode == 0x11 && !value.is_ref())
                    {
                        return Err(Error::execution(
                            "return type disagrees with register value",
                        ));
                    }
                    return Ok(Some(value.clone()));
                }
                0x12 => write(&mut reg, a, Value::Int(((b as i8) << 4 >> 4) as i32))?,
                0x13 => {
                    width = 2;
                    write(&mut reg, aa, Value::Int(i32::from(get(1)? as i16)))?;
                }
                0x14 => {
                    width = 3;
                    let value = u32::from(get(1)?) | u32::from(get(2)?) << 16;
                    write(&mut reg, aa, Value::Int(value as i32))?;
                }
                0x15 => {
                    width = 2;
                    write(&mut reg, aa, Value::Int(i32::from(get(1)?) << 16))?;
                }
                0x16..=0x19 => {
                    let value = match opcode {
                        0x16 => {
                            width = 2;
                            i64::from(get(1)? as i16)
                        }
                        0x17 => {
                            width = 3;
                            i64::from((u32::from(get(1)?) | u32::from(get(2)?) << 16) as i32)
                        }
                        0x18 => {
                            width = 5;
                            (i64::from(get(4)?) << 48)
                                | (i64::from(get(3)?) << 32)
                                | (i64::from(get(2)?) << 16)
                                | i64::from(get(1)?)
                        }
                        _ => {
                            width = 2;
                            i64::from(get(1)?) << 48
                        }
                    };
                    write_wide(&mut reg, aa, value)?;
                }
                0x1a | 0x1b => {
                    width = if opcode == 0x1a { 2 } else { 3 };
                    let id = u32::from(get(1)?)
                        | if width == 3 {
                            u32::from(get(2)?) << 16
                        } else {
                            0
                        };
                    write(&mut reg, aa, Value::Text(dex.text(id)?))?;
                }
                0x22 => {
                    width = 2;
                    let value = self.allocate(dex, dex.check_type(get(1)?)?)?;
                    write(&mut reg, aa, value)?;
                }
                0x28..=0x2a => {
                    let offset = match opcode {
                        0x28 => i32::from(aa as i8),
                        0x29 => i32::from(get(1)? as i16),
                        _ => (u32::from(get(1)?) | u32::from(get(2)?) << 16) as i32,
                    };
                    pc = target(pc, offset, code.instructions.len() / 2)?;
                    continue;
                }
                0x32..=0x3d => {
                    width = 2;
                    let offset = i32::from(get(1)? as i16);
                    let (left, right, kind) = if opcode <= 0x37 {
                        (read(&reg, a)?, read(&reg, b)?, opcode - 0x32)
                    } else {
                        (read(&reg, aa)?, &Value::Int(0), opcode - 0x38)
                    };
                    if compare(kind, left, right)? {
                        pc = target(pc, offset, code.instructions.len() / 2)?;
                        continue;
                    }
                }
                0x52 | 0x54 | 0x59 | 0x5b => {
                    width = 2;
                    let field_id = get(1)?;
                    let field = dex.field(field_id)?;
                    let object = read(&reg, b)?.reference()?;
                    let object_class = self.heap[object].class;
                    if !dex.inherits(object_class, dex.type_name(field.class)) {
                        return Err(Error::execution(
                            "instance field receiver does not match declaring class",
                        ));
                    }
                    let reference_field = matches!(opcode, 0x54 | 0x5b);
                    let field_type = dex.type_name(field.ty);
                    let valid_type = if reference_field {
                        field_type.starts_with(['L', '['])
                    } else {
                        field_type == "I"
                    };
                    if !valid_type {
                        return Err(Error::unsupported(format!(
                            "field {}:{} for opcode 0x{opcode:02x}",
                            dex.text(field.name)?,
                            field_type
                        )));
                    }
                    let fields = &mut self.heap[object].fields;
                    if matches!(opcode, 0x52 | 0x54) {
                        let default = if reference_field {
                            Value::Null
                        } else {
                            Value::Int(0)
                        };
                        write(
                            &mut reg,
                            a,
                            fields.get(&field_id).cloned().unwrap_or(default),
                        )?;
                    } else {
                        let value = read(&reg, a)?.clone();
                        if (reference_field && !value.is_ref())
                            || (!reference_field && !matches!(value, Value::Int(_)))
                        {
                            return Err(Error::execution("cannot store register value in field"));
                        }
                        fields.insert(field_id, value);
                    }
                }
                0x6e..=0x72 | 0x74..=0x78 => {
                    width = 3;
                    let method_id = get(1)? as usize;
                    let encoded = get(2)? as usize;
                    let (invoke, registers) = if opcode <= 0x72 {
                        let regs = [
                            encoded & 15,
                            (encoded >> 4) & 15,
                            (encoded >> 8) & 15,
                            encoded >> 12,
                            a,
                        ];
                        let selected = regs
                            .get(..b)
                            .ok_or_else(|| Error::malformed("too many invoke arguments"))?;
                        (opcode, selected.to_vec())
                    } else {
                        (opcode - 6, (encoded..encoded + aa).collect())
                    };
                    let args = registers
                        .into_iter()
                        .map(|i| read(&reg, i).cloned())
                        .collect::<Result<Vec<_>>>()?;
                    pending = self
                        .invoke(dex, invoke, method_id, args, depth + 1)
                        .map_err(|e| e.context(&format!("invoke at code unit {pc}")))?;
                }
                0x90..=0x92 => {
                    width = 2;
                    let operand = get(1)? as usize;
                    let value = arithmetic(
                        opcode - 0x90,
                        read(&reg, operand & 255)?.integer()?,
                        read(&reg, operand >> 8)?.integer()?,
                    );
                    write(&mut reg, aa, Value::Int(value))?;
                }
                0xb0..=0xb2 => {
                    let value = arithmetic(
                        opcode - 0xb0,
                        read(&reg, a)?.integer()?,
                        read(&reg, b)?.integer()?,
                    );
                    write(&mut reg, a, Value::Int(value))?;
                }
                0xd0..=0xd2 => {
                    width = 2;
                    let rhs = i32::from(get(1)? as i16);
                    let kind = opcode - 0xd0;
                    let lhs = read(&reg, b)?.integer()?;
                    let value = if kind == 1 {
                        rhs.wrapping_sub(lhs)
                    } else {
                        arithmetic(kind, lhs, rhs)
                    };
                    write(&mut reg, a, Value::Int(value))?;
                }
                0xd8..=0xda => {
                    width = 2;
                    let word = get(1)?;
                    let kind = opcode - 0xd8;
                    let lhs = read(&reg, (word & 255) as usize)?.integer()?;
                    let rhs = i32::from((word >> 8) as i8);
                    let value = if kind == 1 {
                        rhs.wrapping_sub(lhs)
                    } else {
                        arithmetic(kind, lhs, rhs)
                    };
                    write(&mut reg, aa, Value::Int(value))?;
                }
                _ => {
                    return Err(Error::unsupported(format!(
                        "opcode 0x{opcode:02x} at code unit {pc}"
                    )))
                }
            }
            pc += width;
        }
        Err(Error::malformed("method body ended without a return"))
    }

    fn invoke(
        &mut self,
        dex: &Dex,
        invoke: u8,
        id: usize,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<Return> {
        let reference = dex.method(id)?;
        let is_static = invoke == 0x71;
        let actual = if is_static {
            id
        } else {
            let receiver = args
                .first()
                .ok_or_else(|| Error::malformed("instance call has no receiver"))?
                .reference()?;
            if matches!(invoke, 0x6e | 0x72) {
                dex.resolve_virtual(self.heap[receiver].class, reference)
                    .unwrap_or(id)
            } else {
                id
            }
        };
        if let Some(declared_static) = dex.is_static(actual) {
            if declared_static != is_static {
                return Err(Error::malformed("invoke disagrees with method static flag"));
            }
            return self.execute(dex, actual, args, depth);
        }
        if is_static {
            return Err(Error::unsupported(dex.signature(reference)));
        }
        self.framework(dex, reference, &args)
    }

    fn framework(&mut self, dex: &Dex, method: &Method, args: &[Value]) -> Result<Return> {
        let owner = dex.type_name(method.class);
        let name = dex.text(method.name)?;
        let desc = dex.descriptor(method);
        let receiver = args
            .first()
            .ok_or_else(|| Error::malformed("framework call has no receiver"))?
            .reference()?;
        let receiver_class = dex.type_name(self.heap[receiver].class);
        let parameter = |i| {
            args.get(i)
                .ok_or_else(|| Error::malformed("missing framework method argument"))
        };
        let matches_owner = dex.inherits(self.heap[receiver].class, owner)
            || (owner == TEXT_VIEW && receiver_class == BUTTON);
        match (owner, name.as_ref(), desc.as_str()) {
            ("Ljava/lang/Object;", "<init>", "()V") if args.len() == 1 => {}
            (ACTIVITY, "<init>", "()V") if matches_owner && args.len() == 1 => {}
            (HANDLER, "<init>", "()V") if matches_owner && args.len() == 1 => {}
            (ACTIVITY, "onCreate", "(Landroid/os/Bundle;)V")
                if matches_owner && args.len() == 2 && parameter(1)?.is_ref() => {}
            (BUTTON | TEXT_VIEW | LINEAR_LAYOUT, "<init>", "(Landroid/content/Context;)V")
                if matches_owner && args.len() == 2 =>
            {
                let context = parameter(1)?.reference()?;
                if !dex.inherits(self.heap[context].class, ACTIVITY) {
                    return Err(Error::execution(
                        "view constructor requires an Activity context",
                    ));
                }
            }
            (LINEAR_LAYOUT, "setOrientation", "(I)V")
                if matches_owner && args.len() == 2 && parameter(1)?.integer()? == 1 => {}
            (BUTTON | TEXT_VIEW, "setText", "(Ljava/lang/CharSequence;)V")
                if matches_owner && args.len() == 2 =>
            {
                let value = match parameter(1)? {
                    Value::Text(text) if text.len() <= 4096 => Some(Rc::clone(text)),
                    Value::Null | Value::Int(0) => None,
                    _ => {
                        return Err(Error::unsupported(
                            "setText requires a literal string of at most 4096 bytes or null",
                        ))
                    }
                };
                self.heap[receiver].text = value;
            }
            (BUTTON, "setOnClickListener", "(Landroid/view/View$OnClickListener;)V")
                if matches_owner && args.len() == 2 =>
            {
                let listener = parameter(1)?.reference()?;
                self.heap[receiver].click = Some(listener);
            }
            (HANDLER, "postDelayed", "(Ljava/lang/Runnable;J)Z")
                if matches_owner && args.len() == 4 =>
            {
                let callback = parameter(1)?.reference()?;
                let delay = read_wide(parameter(2)?, parameter(3)?)?;
                self.schedule(callback, delay)?;
                return Ok(Some(Value::Int(1)));
            }
            (
                _,
                "getSharedPreferences",
                "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
            ) if args.len() == 3
                && dex.inherits(self.heap[receiver].class, ACTIVITY)
                && (dex.inherits(method.class, ACTIVITY)
                    || matches!(
                        owner,
                        "Landroid/content/Context;" | "Landroid/content/ContextWrapper;"
                    )) =>
            {
                let scope = parameter(1)?.text(128)?;
                if parameter(2)?.integer()? != 0 {
                    return Err(Error::unsupported(
                        "SharedPreferences requires MODE_PRIVATE",
                    ));
                }
                let value =
                    self.allocate_object(dex.type_id(PREFS)?, Handle::Preferences(scope))?;
                return Ok(Some(value));
            }
            (PREFS, "getInt", "(Ljava/lang/String;I)I") if args.len() == 3 => {
                let scope = self.preference_scope(receiver)?;
                let key = parameter(1)?.text(128)?;
                let default = parameter(2)?.integer()?;
                let value = self
                    .prefs
                    .get(&scope)
                    .and_then(|entry| entry.get(&key))
                    .copied()
                    .unwrap_or(default);
                return Ok(Some(Value::Int(value)));
            }
            (PREFS, "edit", "()Landroid/content/SharedPreferences$Editor;") if args.len() == 1 => {
                let scope = self.preference_scope(receiver)?;
                let value = self.allocate_object(
                    dex.type_id(EDITOR)?,
                    Handle::Editor {
                        scope,
                        staged: IntEntries::new(),
                    },
                )?;
                return Ok(Some(value));
            }
            (
                EDITOR,
                "putInt",
                "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
            ) if args.len() == 3 => {
                let key = parameter(1)?.text(128)?;
                let value = parameter(2)?.integer()?;
                let Handle::Editor { staged, .. } = &mut self.heap[receiver].handle else {
                    return Err(Error::execution("invalid SharedPreferences editor"));
                };
                if staged.len() >= 128 && !staged.contains_key(&key) {
                    return Err(Error::execution("preference editor key budget exceeded"));
                }
                staged.insert(key, value);
                return Ok(Some(Value::Ref(receiver)));
            }
            (EDITOR, "apply", "()V") if args.len() == 1 => self.apply_preferences(receiver)?,
            (LINEAR_LAYOUT, "addView", "(Landroid/view/View;)V")
                if matches_owner && args.len() == 2 =>
            {
                let child = parameter(1)?.reference()?;
                if child == receiver
                    || !matches!(dex.type_name(self.heap[child].class), BUTTON | TEXT_VIEW)
                    || self.heap[child].parent.is_some()
                    || self.root == Some(child)
                {
                    return Err(Error::unsupported(
                        "LinearLayout children must be unattached text views or buttons",
                    ));
                }
                self.heap[child].parent = Some(receiver);
                self.heap[receiver].children.push(child);
            }
            (_, "setContentView", "(Landroid/view/View;)V")
                if args.len() == 2
                    && dex.inherits(method.class, ACTIVITY)
                    && dex.inherits(self.heap[receiver].class, ACTIVITY) =>
            {
                let root = parameter(1)?.reference()?;
                if self.heap[root].parent.is_some()
                    || !matches!(
                        dex.type_name(self.heap[root].class),
                        LINEAR_LAYOUT | TEXT_VIEW | BUTTON
                    )
                {
                    return Err(Error::unsupported(
                        "setContentView requires an unattached supported view",
                    ));
                }
                self.root = Some(root);
            }
            _ => return Err(Error::unsupported(dex.signature(method))),
        }
        Ok(None)
    }

    fn schedule(&mut self, callback: usize, delay: i64) -> Result<()> {
        if self.timers.len() >= 128 {
            return Err(Error::execution("pending callback budget exceeded"));
        }
        let due = self
            .now_ms
            .checked_add(delay.max(0) as u64)
            .ok_or_else(|| Error::execution("callback time overflow"))?;
        self.timers.insert((due, self.next_timer), callback);
        self.next_timer = self
            .next_timer
            .checked_add(1)
            .ok_or_else(|| Error::execution("callback sequence overflow"))?;
        Ok(())
    }

    fn preference_scope(&self, handle: usize) -> Result<Rc<str>> {
        match &self.heap[handle].handle {
            Handle::Preferences(scope) => Ok(Rc::clone(scope)),
            _ => Err(Error::execution("invalid SharedPreferences handle")),
        }
    }

    fn apply_preferences(&mut self, handle: usize) -> Result<()> {
        let Handle::Editor { scope, staged } = &mut self.heap[handle].handle else {
            return Err(Error::execution("invalid SharedPreferences editor"));
        };
        if self.prefs.len() >= 32 && !self.prefs.contains_key(scope) {
            return Err(Error::execution("preference scope budget exceeded"));
        }
        let target = self.prefs.entry(Rc::clone(scope)).or_default();
        let new_keys = staged
            .keys()
            .filter(|key| !target.contains_key(*key))
            .count();
        if target.len() + new_keys > 128 {
            return Err(Error::execution("preference key budget exceeded"));
        }
        target.append(staged);
        Ok(())
    }
}

fn read(registers: &[Value], id: usize) -> Result<&Value> {
    match registers.get(id) {
        Some(value) if *value != Value::Uninitialised => Ok(value),
        Some(_) => Err(Error::malformed(format!(
            "read of uninitialised register v{id}"
        ))),
        None => Err(Error::malformed(format!("invalid register v{id}"))),
    }
}

fn write(registers: &mut [Value], id: usize, value: Value) -> Result<()> {
    let register = registers
        .get_mut(id)
        .ok_or_else(|| Error::malformed(format!("invalid register v{id}")))?;
    *register = value;
    Ok(())
}

fn read_wide(low: &Value, high: &Value) -> Result<i64> {
    match (low, high) {
        (Value::Long(value), Value::WideHigh) => Ok(*value),
        _ => Err(Error::execution("expected an intact wide register pair")),
    }
}

fn write_wide(registers: &mut [Value], id: usize, value: i64) -> Result<()> {
    write(registers, id, Value::Long(value))?;
    write(registers, id + 1, Value::WideHigh)
}

fn target(pc: usize, offset: i32, limit: usize) -> Result<usize> {
    pc.checked_add_signed(offset as isize)
        .filter(|&target| target < limit)
        .ok_or_else(|| Error::malformed("branch target is outside method"))
}

fn compare(kind: u8, lhs: &Value, rhs: &Value) -> Result<bool> {
    Ok(match kind {
        0 => lhs.equals(rhs),
        1 => !lhs.equals(rhs),
        2 => lhs.integer()? < rhs.integer()?,
        3 => lhs.integer()? >= rhs.integer()?,
        4 => lhs.integer()? > rhs.integer()?,
        _ => lhs.integer()? <= rhs.integer()?,
    })
}

fn arithmetic(kind: u8, lhs: i32, rhs: i32) -> i32 {
    match kind {
        0 => lhs.wrapping_add(rhs),
        1 => lhs.wrapping_sub(rhs),
        _ => lhs.wrapping_mul(rhs),
    }
}
