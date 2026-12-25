use super::class::{about, text};
use super::*;

struct Stack(Vec<Value>);

impl Stack {
    fn push(&mut self, value: Value) {
        self.0.push(value);
    }

    fn pop(&mut self) -> Value {
        self.0.pop().unwrap_or(Value::NULL)
    }

    fn int(&mut self) -> i32 {
        self.pop().int()
    }

    fn long(&mut self) -> i64 {
        self.pop().long()
    }

    fn float(&mut self) -> f32 {
        self.pop().float()
    }

    fn double(&mut self) -> f64 {
        self.pop().double()
    }

    fn id(&mut self) -> Id {
        self.pop().id()
    }

    fn take(&mut self, count: usize) -> Vec<Value> {
        let start = self.0.len().saturating_sub(count);
        self.0.split_off(start)
    }

    fn pair(&mut self) -> Vec<Value> {
        let top = self.pop();
        if top.wide() {
            return vec![top];
        }
        vec![self.pop(), top]
    }

    fn tuck(&mut self, copied: Vec<Value>, under: Vec<Value>) {
        for value in copied.iter().chain(&under).chain(&copied) {
            self.push(*value);
        }
    }
}

fn order<T: PartialOrd>(a: T, b: T, unordered: i32) -> i32 {
    a.partial_cmp(&b).map_or(unordered, |order| order as i32)
}

macro_rules! binary {
    ($stack:ident, $pop:ident, $kind:ident, $apply:expr) => {{
        let right = $stack.$pop();
        let left = $stack.$pop();
        $stack.push(Value::$kind($apply(left, right)));
    }};
}

macro_rules! convert {
    ($stack:ident, $pop:ident, $kind:ident, $to:ty) => {{
        let value = $stack.$pop();
        $stack.push(Value::$kind(value as $to));
    }};
}

impl Vm {
    pub(super) fn run(&mut self, class: ClassId, method: usize, args: &[Value]) -> Outcome {
        if self.depth >= DEEPEST {
            return Err(Fault::Thrown);
        }
        if let Some((label, hook)) = self.classes[class].methods[method].hook {
            return hook(
                self,
                Call {
                    label,
                    class,
                    method,
                },
                args,
            );
        }
        self.depth += 1;
        let result = self.steps(class, method, args);
        self.depth -= 1;
        if cfg!(test) && result.is_err() {
            let owner = self.name(self.classes[class].name);
            let name = self.name(self.classes[class].methods[method].name);
            self.report(format!("FAILED {:2} {owner}.{name}", self.depth));
        }
        result
    }

    pub(super) fn steps(&mut self, class: ClassId, method: usize, args: &[Value]) -> Outcome {
        let Some(code) = self.classes[class].methods[method].code.clone() else {
            return Err(Fault::Thrown);
        };
        let mut locals = vec![Value::NULL; code.room.max(args.len() * 2)];
        let mut next = 0;
        for arg in args {
            locals[next] = *arg;
            next += 1 + usize::from(arg.wide());
        }
        let bytes = &*code.bytes;
        let short = |at: usize| i16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let index = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let word = |at: usize| {
            i32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let jump = |at: usize, by: i32| (at as i64 + i64::from(by)) as usize;
        let mut stack = Stack(Vec::with_capacity(8));
        let mut at = 0;
        while at < bytes.len() {
            if self.fuel == 0 {
                return Err(Fault::Fuel);
            }
            self.fuel -= 1;
            let start = at;
            let op = bytes[at];
            at += 1;
            match op {
                0 | 194 | 195 => {
                    if op != 0 {
                        stack.pop();
                    }
                }
                1 => stack.push(Value::NULL),
                2..=8 => stack.push(Value::Int(i32::from(op) - 3)),
                9 | 10 => stack.push(Value::Long(i64::from(op) - 9)),
                11..=13 => stack.push(Value::Float(f32::from(op - 11))),
                14 | 15 => stack.push(Value::Double(f64::from(op - 14))),
                16 => {
                    stack.push(Value::Int((bytes[at] as i8).into()));
                    at += 1;
                }
                17 => {
                    stack.push(Value::Int(short(at).into()));
                    at += 2;
                }
                18 => {
                    let value = self.constant(class, bytes[at].into())?;
                    stack.push(value);
                    at += 1;
                }
                19 | 20 => {
                    let value = self.constant(class, index(at))?;
                    stack.push(value);
                    at += 2;
                }
                21..=25 => {
                    stack.push(locals[usize::from(bytes[at])]);
                    at += 1;
                }
                26..=45 => stack.push(locals[usize::from((op - 26) % 4)]),
                46..=53 => {
                    let (place, array) = (stack.int(), stack.id());
                    let Object::Array(items) = &self.heap[array as usize] else {
                        return Err(Fault::Thrown);
                    };
                    let item = usize::try_from(place).ok().and_then(|at| items.get(at));
                    stack.push(*item.ok_or(Fault::Thrown)?);
                }
                54..=58 => {
                    locals[usize::from(bytes[at])] = stack.pop();
                    at += 1;
                }
                59..=78 => locals[usize::from((op - 59) % 4)] = stack.pop(),
                79..=86 => {
                    let (value, place, array) = (stack.pop(), stack.int(), stack.id());
                    let value = match op {
                        84 => Value::Int((value.int() as i8).into()),
                        85 => Value::Int((value.int() as u16).into()),
                        86 => Value::Int((value.int() as i16).into()),
                        _ => value,
                    };
                    let Object::Array(items) = &mut self.heap[array as usize] else {
                        return Err(Fault::Thrown);
                    };
                    let item = usize::try_from(place).ok().and_then(|at| items.get_mut(at));
                    *item.ok_or(Fault::Thrown)? = value;
                }
                87 => {
                    stack.pop();
                }
                88 => {
                    stack.pair();
                }
                89 => {
                    let top = stack.pop();
                    stack.tuck(vec![top], Vec::new());
                }
                90 => {
                    let (top, under) = (stack.pop(), stack.pop());
                    stack.tuck(vec![top], vec![under]);
                }
                91 => {
                    let top = stack.pop();
                    let under = stack.pair();
                    stack.tuck(vec![top], under);
                }
                92 => {
                    let top = stack.pair();
                    stack.tuck(top, Vec::new());
                }
                93 => {
                    let top = stack.pair();
                    let under = stack.pop();
                    stack.tuck(top, vec![under]);
                }
                94 => {
                    let top = stack.pair();
                    let under = stack.pair();
                    stack.tuck(top, under);
                }
                95 => {
                    let (top, under) = (stack.pop(), stack.pop());
                    stack.push(top);
                    stack.push(under);
                }
                96 => binary!(stack, int, Int, i32::wrapping_add),
                97 => binary!(stack, long, Long, i64::wrapping_add),
                98 => binary!(stack, float, Float, |a: f32, b: f32| a + b),
                99 => binary!(stack, double, Double, |a: f64, b: f64| a + b),
                100 => binary!(stack, int, Int, i32::wrapping_sub),
                101 => binary!(stack, long, Long, i64::wrapping_sub),
                102 => binary!(stack, float, Float, |a: f32, b: f32| a - b),
                103 => binary!(stack, double, Double, |a: f64, b: f64| a - b),
                104 => binary!(stack, int, Int, i32::wrapping_mul),
                105 => binary!(stack, long, Long, i64::wrapping_mul),
                106 => binary!(stack, float, Float, |a: f32, b: f32| a * b),
                107 => binary!(stack, double, Double, |a: f64, b: f64| a * b),
                108 | 112 => {
                    let (right, left) = (stack.int(), stack.int());
                    if right == 0 {
                        return Err(Fault::Thrown);
                    }
                    stack.push(Value::Int(if op == 108 {
                        left.wrapping_div(right)
                    } else {
                        left.wrapping_rem(right)
                    }));
                }
                109 | 113 => {
                    let (right, left) = (stack.long(), stack.long());
                    if right == 0 {
                        return Err(Fault::Thrown);
                    }
                    stack.push(Value::Long(if op == 109 {
                        left.wrapping_div(right)
                    } else {
                        left.wrapping_rem(right)
                    }));
                }
                110 => binary!(stack, float, Float, |a: f32, b: f32| a / b),
                111 => binary!(stack, double, Double, |a: f64, b: f64| a / b),
                114 => binary!(stack, float, Float, |a: f32, b: f32| a % b),
                115 => binary!(stack, double, Double, |a: f64, b: f64| a % b),
                116 => {
                    let value = stack.int();
                    stack.push(Value::Int(value.wrapping_neg()));
                }
                117 => {
                    let value = stack.long();
                    stack.push(Value::Long(value.wrapping_neg()));
                }
                118 => {
                    let value = stack.float();
                    stack.push(Value::Float(-value));
                }
                119 => {
                    let value = stack.double();
                    stack.push(Value::Double(-value));
                }
                120 => binary!(stack, int, Int, |a: i32, b: i32| a.wrapping_shl(b as u32)),
                122 => binary!(stack, int, Int, |a: i32, b: i32| a.wrapping_shr(b as u32)),
                124 => binary!(stack, int, Int, |a: i32, b: i32| {
                    (a as u32).wrapping_shr(b as u32) as i32
                }),
                121 | 123 | 125 => {
                    let (by, value) = (stack.int() as u32, stack.long());
                    stack.push(Value::Long(match op {
                        121 => value.wrapping_shl(by),
                        123 => value.wrapping_shr(by),
                        _ => (value as u64).wrapping_shr(by) as i64,
                    }));
                }
                126 => binary!(stack, int, Int, |a: i32, b: i32| a & b),
                127 => binary!(stack, long, Long, |a: i64, b: i64| a & b),
                128 => binary!(stack, int, Int, |a: i32, b: i32| a | b),
                129 => binary!(stack, long, Long, |a: i64, b: i64| a | b),
                130 => binary!(stack, int, Int, |a: i32, b: i32| a ^ b),
                131 => binary!(stack, long, Long, |a: i64, b: i64| a ^ b),
                132 => {
                    let slot = &mut locals[usize::from(bytes[at])];
                    let by = i32::from(bytes[at + 1] as i8);
                    *slot = Value::Int(slot.int().wrapping_add(by));
                    at += 2;
                }
                133 => convert!(stack, int, Long, i64),
                134 => convert!(stack, int, Float, f32),
                135 => convert!(stack, int, Double, f64),
                136 => convert!(stack, long, Int, i32),
                137 => convert!(stack, long, Float, f32),
                138 => convert!(stack, long, Double, f64),
                139 => convert!(stack, float, Int, i32),
                140 => convert!(stack, float, Long, i64),
                141 => convert!(stack, float, Double, f64),
                142 => convert!(stack, double, Int, i32),
                143 => convert!(stack, double, Long, i64),
                144 => convert!(stack, double, Float, f32),
                145 => {
                    let value = stack.int();
                    stack.push(Value::Int((value as i8).into()));
                }
                146 => {
                    let value = stack.int();
                    stack.push(Value::Int((value as u16).into()));
                }
                147 => {
                    let value = stack.int();
                    stack.push(Value::Int((value as i16).into()));
                }
                148 => binary!(stack, long, Int, |a, b| order(a, b, 0)),
                149 | 150 => {
                    let unordered = if op == 149 { -1 } else { 1 };
                    binary!(stack, float, Int, |a, b| order(a, b, unordered));
                }
                151 | 152 => {
                    let unordered = if op == 151 { -1 } else { 1 };
                    binary!(stack, double, Int, |a, b| order(a, b, unordered));
                }
                153..=166 | 198 | 199 => {
                    let holds = match op {
                        153..=158 => {
                            let value = stack.int();
                            compare(op - 153, value.cmp(&0))
                        }
                        159..=164 => {
                            let (right, left) = (stack.int(), stack.int());
                            compare(op - 159, left.cmp(&right))
                        }
                        165 | 166 => {
                            let (right, left) = (stack.id(), stack.id());
                            (left == right) == (op == 165)
                        }
                        _ => (stack.id() == 0) == (op == 198),
                    };
                    at = if holds {
                        jump(start, short(at).into())
                    } else {
                        at + 2
                    };
                }
                167 => at = jump(start, short(at).into()),
                200 => at = jump(start, word(at)),
                170 => {
                    let base = at.next_multiple_of(4);
                    let (low, high) = (word(base + 4), word(base + 8));
                    let value = stack.int();
                    let by = if (low..=high).contains(&value) {
                        word(base + 12 + (value - low) as usize * 4)
                    } else {
                        word(base)
                    };
                    at = jump(start, by);
                }
                171 => {
                    let base = at.next_multiple_of(4);
                    let value = stack.int();
                    let count = word(base + 4).max(0) as usize;
                    let mut cases = (0..count).map(|case| base + 8 + case * 8);
                    let case = cases.find(|case| word(*case) == value);
                    at = jump(start, word(case.map_or(base, |case| case + 4)));
                }
                172..=176 => return Ok(stack.pop()),
                177 => return Ok(Value::NULL),
                178..=181 => {
                    self.field(class, index(at), op, &mut stack)?;
                    at += 2;
                }
                182..=185 => {
                    self.member_call(class, index(at), op, &mut stack)?;
                    at += if op == 185 { 4 } else { 2 };
                }
                186 => {
                    let value = self.dynamic(class, index(at), &mut stack);
                    match value {
                        Ok(Some(value)) => stack.push(value),
                        Ok(None) => {}
                        Err(fault) => return Err(fault),
                    }
                    at += 4;
                }
                187 => {
                    let owner = self.class_at(class, index(at));
                    let object = self.create(owner);
                    stack.push(Value::Ref(object));
                    at += 2;
                }
                188 | 189 => {
                    let zero = match (op, bytes[at]) {
                        (189, _) => Value::NULL,
                        (_, 6) => Value::Float(0.0),
                        (_, 7) => Value::Double(0.0),
                        (_, 11) => Value::Long(0),
                        _ => Value::Int(0),
                    };
                    let size = stack.int();
                    let array = self.array(size, zero)?;
                    stack.push(array);
                    at += if op == 188 { 1 } else { 2 };
                }
                190 => {
                    let array = stack.pop();
                    let size = match &self.heap[array.id() as usize] {
                        Object::Array(items) => items.len(),
                        _ => 0,
                    };
                    stack.push(Value::Int(size as i32));
                }
                191 => {
                    let thrown = stack.pop();
                    if cfg!(test)
                        && let Some(kind) = self.class_of(thrown)
                    {
                        let kind = self.name(self.classes[kind].name);
                        let owner = self.name(self.classes[class].name);
                        self.report(format!("THROW {kind} at {owner}:{at}"));
                    }
                    return Err(Fault::Thrown);
                }
                192 => at += 2,
                193 => {
                    let wanted = self.class_at(class, index(at));
                    let id = stack.id();
                    let is = self.instance_of(id, wanted);
                    stack.push(Value::Int(is.into()));
                    at += 2;
                }
                196 => {
                    let slot = usize::from(index(at + 1));
                    match bytes[at] {
                        21..=25 => stack.push(locals[slot]),
                        54..=58 => locals[slot] = stack.pop(),
                        132 => {
                            let by = i32::from(short(at + 3));
                            locals[slot] = Value::Int(locals[slot].int().wrapping_add(by));
                            at += 2;
                        }
                        _ => return Err(Fault::Thrown),
                    }
                    at += 3;
                }
                197 => {
                    let kind = {
                        let constants = self.classes[class].constants.clone();
                        text(&constants, index(at)).ok_or(Fault::Thrown)?
                    };
                    let sizes = stack.take(bytes[at + 2].into());
                    let inner = kind.trim_start_matches('[').bytes().next();
                    let zero = Value::zero(inner.unwrap_or(b'L'));
                    let array = self.grid(&sizes, zero)?;
                    stack.push(array);
                    at += 3;
                }
                _ => return Err(Fault::Thrown),
            }
        }
        Err(Fault::Thrown)
    }

    pub(super) fn array(&mut self, size: i32, zero: Value) -> Outcome {
        let size = usize::try_from(size).map_err(|_| Fault::Thrown)?;
        if size > 1 << 20 {
            return Err(Fault::Thrown);
        }
        self.give(Object::Array(vec![zero; size]))
    }

    fn grid(&mut self, sizes: &[Value], zero: Value) -> Outcome {
        let Some((first, rest)) = sizes.split_first() else {
            return Ok(zero);
        };
        if rest.is_empty() {
            return self.array(first.int(), zero);
        }
        let mut rows = Vec::new();
        for _ in 0..first.int().clamp(0, 4096) {
            rows.push(self.grid(rest, zero)?);
        }
        self.give(Object::Array(rows))
    }

    pub(super) fn class_at(&mut self, class: ClassId, index: u16) -> ClassId {
        let constants = self.classes[class].constants.clone();
        let name = text(&constants, index).unwrap_or_else(|| "java/lang/Object".into());
        self.class(&name)
    }

    pub(super) fn instance_of(&mut self, id: Id, wanted: ClassId) -> bool {
        if id == 0 {
            return false;
        }
        let name = self.name(self.classes[wanted].name);
        match &self.heap[id as usize] {
            Object::Instance(class, _) => self.is_a(*class, wanted) || &*name == "java/lang/Object",
            Object::Lambda(lambda) => lambda.api == wanted,
            Object::Text(_) => &*name == "java/lang/String",
            Object::Boxed(inner) => matches!(
                (&*name, inner),
                ("java/lang/Integer", Value::Int(_))
                    | ("java/lang/Float", Value::Float(_))
                    | ("java/lang/Double", Value::Double(_))
                    | ("java/lang/Long", Value::Long(_))
                    | ("java/lang/Number", _)
            ),
            Object::List(_) => name.ends_with("List") || name.ends_with("Collection"),
            Object::Map(_) => name.ends_with("Map"),
            Object::Set(_) => name.ends_with("Set") || name.ends_with("Collection"),
            Object::Plain(class) => *class == wanted,
            _ => false,
        }
    }

    fn constant(&mut self, class: ClassId, index: u16) -> Outcome {
        let constants = self.classes[class].constants.clone();
        Ok(match constants.get(usize::from(index)) {
            Some(Constant::Int(value)) => Value::Int(*value),
            Some(Constant::Float(value)) => Value::Float(*value),
            Some(Constant::Long(value)) => Value::Long(*value),
            Some(Constant::Double(value)) => Value::Double(*value),
            Some(Constant::Literal(_)) => {
                let text = text(&constants, index).ok_or(Fault::Thrown)?;
                Value::Ref(self.literal(&text))
            }
            Some(Constant::Class(_)) => {
                let class = self.class_at(class, index);
                self.mirror(class)
            }
            _ => Value::NULL,
        })
    }

    fn resolve(&mut self, class: ClassId, index: u16, op: u8) -> Result<Link, Fault> {
        if let Some(link) = self.classes[class].links[usize::from(index)] {
            return Ok(link);
        }
        let constants = self.classes[class].constants.clone();
        let Some(Constant::Member { owner, about: at }) = constants.get(usize::from(index)) else {
            return Err(Fault::Thrown);
        };
        let (name, kind) = about(&constants, *at).ok_or(Fault::Thrown)?;
        let first = kind.bytes().next().unwrap_or(b'L');
        let (name, kind) = (self.sym(&name), self.sym(&kind));
        let owner = self.class_at(class, *owner);
        let same = |slot: &Slot| (slot.name, slot.kind) == (name, kind);
        let link = match op {
            178 | 179 => {
                let mut found = None;
                let mut queue = vec![owner];
                while let Some(at) = queue.pop() {
                    if let Some(slot) = self.classes[at].statics.iter().position(same) {
                        found = Some(Link::Static(at, slot));
                        break;
                    }
                    queue.extend(&self.classes[at].interfaces);
                    queue.extend(self.classes[at].parent);
                }
                found.unwrap_or(Link::Foreign(name, first))
            }
            180 | 181 => {
                let slot = self.classes[owner].slots.iter().rposition(same);
                slot.map_or(Link::Foreign(name, first), Link::Slot)
            }
            _ => Link::Method(owner, name, kind),
        };
        self.classes[class].links[usize::from(index)] = Some(link);
        Ok(link)
    }

    fn field(
        &mut self,
        class: ClassId,
        index: u16,
        op: u8,
        stack: &mut Stack,
    ) -> Result<(), Fault> {
        match (self.resolve(class, index, op)?, op) {
            (Link::Static(owner, slot), 178) => {
                self.prepare(owner);
                stack.push(self.classes[owner].statics[slot].value);
            }
            (Link::Static(owner, slot), _) => {
                self.prepare(owner);
                self.classes[owner].statics[slot].value = stack.pop();
            }
            (Link::Slot(slot), 180) => {
                let value = match &self.heap[stack.id() as usize] {
                    Object::Instance(_, slots) => slots.get(slot).copied(),
                    _ => None,
                };
                stack.push(value.unwrap_or_else(|| self.blank(class, index)));
            }
            (Link::Slot(slot), _) => {
                let (value, id) = (stack.pop(), stack.id());
                if let Object::Instance(_, slots) = &mut self.heap[id as usize]
                    && let Some(place) = slots.get_mut(slot)
                {
                    *place = value;
                }
            }
            (Link::Foreign(name, kind), 178) => {
                let _ = name;
                stack.push(Value::zero(kind));
            }
            (Link::Foreign(name, kind), 180) => {
                let id = stack.id();
                let axis = self.axis(name);
                let value = match (&self.heap[id as usize], axis) {
                    (Object::Vector(vector), Some(axis)) => Value::Float(vector[axis]),
                    _ => Value::zero(kind),
                };
                stack.push(value);
            }
            (Link::Foreign(name, _), 181) => {
                let (value, id) = (stack.float(), stack.id());
                let axis = self.axis(name);
                if let (Object::Vector(vector), Some(axis)) = (&mut self.heap[id as usize], axis) {
                    vector[axis] = value;
                }
            }
            _ => {
                stack.pop();
            }
        }
        Ok(())
    }

    fn axis(&self, name: Sym) -> Option<usize> {
        ["x", "y", "z"]
            .iter()
            .position(|axis| **axis == *self.syms_text[name as usize])
    }

    fn blank(&self, class: ClassId, index: u16) -> Value {
        let constants = &self.classes[class].constants;
        let kind = match constants.get(usize::from(index)) {
            Some(Constant::Member { about: at, .. }) => about(constants, *at),
            _ => None,
        };
        let first = kind.and_then(|(_, kind)| kind.bytes().next());
        Value::zero(first.unwrap_or(b'L'))
    }

    fn member_call(
        &mut self,
        class: ClassId,
        index: u16,
        op: u8,
        stack: &mut Stack,
    ) -> Result<(), Fault> {
        let Link::Method(owner, name, kind) = self.resolve(class, index, op)? else {
            return Err(Fault::Thrown);
        };
        let shape = self.shape(kind);
        let args = stack.take(shape.params.len() + usize::from(op != 184));
        let result = match op {
            182 | 185 => self.send(name, kind, &args),
            183 if &*self.syms_text[name as usize] == "<init>" => {
                self.construct(owner, kind, &args)
            }
            183 => self.call(owner, name, kind, &args),
            _ => {
                self.prepare(owner);
                self.call(owner, name, kind, &args)
            }
        };
        let value = match result {
            Ok(value) => value,
            Err(Fault::Thrown) => Value::zero(shape.result),
            Err(fault) => return Err(fault),
        };
        if shape.result != b'V' {
            let fits = matches!(value, Value::Ref(_)) == matches!(shape.result, b'L' | b'[');
            stack.push(if fits {
                value
            } else {
                self.fit(value, shape.result)
            });
        }
        Ok(())
    }

    fn handle(&mut self, class: ClassId, index: u16) -> Option<(u8, ClassId, Sym, Sym)> {
        let constants = self.classes[class].constants.clone();
        let Constant::Handle { mode, member } = constants.get(usize::from(index))? else {
            return None;
        };
        let Constant::Member { owner, about: at } = constants.get(usize::from(*member))? else {
            return None;
        };
        let (name, kind) = about(&constants, *at)?;
        let owner = self.class_at(class, *owner);
        Some((*mode, owner, self.sym(&name), self.sym(&kind)))
    }

    fn dynamic(
        &mut self,
        class: ClassId,
        index: u16,
        stack: &mut Stack,
    ) -> Result<Option<Value>, Fault> {
        let constants = self.classes[class].constants.clone();
        let Some(Constant::Dynamic {
            bootstrap,
            about: at,
        }) = constants.get(usize::from(index))
        else {
            return Err(Fault::Thrown);
        };
        let (name, kind) = about(&constants, *at).ok_or(Fault::Thrown)?;
        let bootstraps = self.classes[class].bootstraps.clone();
        let boot = bootstraps
            .get(usize::from(*bootstrap))
            .ok_or(Fault::Thrown)?;
        let (_, maker, _, _) = self.handle(class, boot.handle).ok_or(Fault::Thrown)?;
        let maker = self.name(self.classes[maker].name);
        let shape = {
            let kind = self.sym(&kind);
            self.shape(kind)
        };
        let args = stack.take(shape.params.len());
        let value = match &*maker {
            "java/lang/invoke/LambdaMetafactory" => {
                let target = boot.args.get(1).ok_or(Fault::Thrown)?;
                let (mode, owner, method, target) =
                    self.handle(class, *target).ok_or(Fault::Thrown)?;
                let api = kind.rsplit_once(")L").map_or("", |(_, api)| api);
                let lambda = Lambda {
                    method: self.sym(&name),
                    api: self.class(api.trim_end_matches(';')),
                    mode,
                    owner,
                    name: method,
                    kind: target,
                    held: args,
                };
                Value::Ref(self.put(Object::Lambda(Arc::new(lambda))))
            }
            "java/lang/invoke/StringConcatFactory" => {
                let recipe = boot.args.first().and_then(|at| text(&constants, *at));
                let recipe = recipe.unwrap_or_else(|| "\u{1}".repeat(args.len()).into());
                let mut values = args.into_iter().zip(&shape.params);
                let mut fixed = boot.args.iter().skip(1);
                let mut built = String::new();
                for part in recipe.chars() {
                    match part {
                        '\u{1}' => match values.next() {
                            Some((value, b'Z')) => {
                                built.push_str(if value.int() != 0 { "true" } else { "false" });
                            }
                            Some((value, b'C')) => {
                                built.extend(char::from_u32(value.int() as u32));
                            }
                            Some((value, _)) => built.push_str(&self.describe(value)?),
                            None => {}
                        },
                        '\u{2}' => {
                            let value = match fixed.next() {
                                Some(at) => self.constant(class, *at)?,
                                None => Value::NULL,
                            };
                            built.push_str(&self.describe(value)?);
                        }
                        _ => built.push(part),
                    }
                }
                Value::Ref(self.put(Object::Text(built.into())))
            }
            "java/lang/runtime/ObjectMethods" => self.record(&name, &args)?,
            "java/lang/runtime/SwitchBootstraps" => {
                let id = args.first().map_or(0, |value| value.id());
                let from = args.get(1).map_or(0, |value| value.int()).max(0) as usize;
                let labels = boot.args.clone();
                let mut picked = labels.len() as i32;
                for (case, label) in labels.iter().enumerate().skip(from) {
                    let hit = match constants.get(usize::from(*label)) {
                        Some(Constant::Class(_)) => {
                            let wanted = self.class_at(class, *label);
                            self.instance_of(id, wanted)
                        }
                        Some(Constant::Literal(_) | Constant::Int(_)) => {
                            let label = self.constant(class, *label)?;
                            let own = self.fit(Value::Ref(id), b'I');
                            match label {
                                Value::Ref(_) => self.equal(Value::Ref(id), label)?,
                                _ => own == label,
                            }
                        }
                        _ => false,
                    };
                    if hit {
                        picked = case as i32;
                        break;
                    }
                }
                Value::Int(if id == 0 { -1 } else { picked })
            }
            _ => Value::zero(shape.result),
        };
        Ok((shape.result != b'V').then_some(value))
    }

    fn record(&mut self, name: &str, args: &[Value]) -> Outcome {
        let slots = |vm: &Self, value: Value| match &vm.heap[value.id() as usize] {
            Object::Instance(class, slots) => Some((*class, slots.clone())),
            _ => None,
        };
        let own = args.first().and_then(|value| slots(self, *value));
        let Some((class, own)) = own else {
            return Err(Fault::Thrown);
        };
        match name {
            "hashCode" => {
                let mut hash = 0i32;
                for value in own {
                    hash = hash.wrapping_mul(31).wrapping_add(self.hash(value)?);
                }
                Ok(Value::Int(hash))
            }
            "equals" => {
                let other = args.get(1).and_then(|value| slots(self, *value));
                let Some((_, other)) = other.filter(|(other, _)| *other == class) else {
                    return Ok(Value::Int(0));
                };
                for (a, b) in own.into_iter().zip(other) {
                    if !self.equal(a, b)? {
                        return Ok(Value::Int(0));
                    }
                }
                Ok(Value::Int(1))
            }
            _ => {
                let mut parts = Vec::new();
                for value in own {
                    parts.push(self.describe(value)?);
                }
                self.give(Object::Text(parts.join(", ").into()))
            }
        }
    }
}

fn compare(test: u8, order: std::cmp::Ordering) -> bool {
    match test {
        0 => order.is_eq(),
        1 => order.is_ne(),
        2 => order.is_lt(),
        3 => order.is_ge(),
        4 => order.is_gt(),
        _ => order.is_le(),
    }
}
