use super::*;

const SEED_STEP: i64 = 0x5_DEEC_E66D;
const SEED_MASK: i64 = (1 << 48) - 1;

fn next_bits(seed: &mut i64, bits: u32) -> i32 {
    *seed = seed.wrapping_mul(SEED_STEP).wrapping_add(11) & SEED_MASK;
    (*seed >> (48 - bits)) as i32
}

fn next_double(seed: &mut i64) -> f64 {
    let high = i64::from(next_bits(seed, 26)) << 27;
    (high + i64::from(next_bits(seed, 27))) as f64 / (1i64 << 53) as f64
}

fn next_below(seed: &mut i64, bound: i32) -> i32 {
    if bound <= 0 {
        return 0;
    }
    if bound & (bound - 1) == 0 {
        return ((i64::from(bound) * i64::from(next_bits(seed, 31))) >> 31) as i32;
    }
    loop {
        let bits = next_bits(seed, 31);
        let value = bits % bound;
        if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
            return value;
        }
    }
}

fn next_gaussian(seed: &mut i64) -> f64 {
    loop {
        let (a, b) = (2.0 * next_double(seed) - 1.0, 2.0 * next_double(seed) - 1.0);
        let size = a * a + b * b;
        if size < 1.0 && size != 0.0 {
            return a * (-2.0 * size.ln() / size).sqrt();
        }
    }
}

fn math(name: &str, args: &[Value]) -> Option<Value> {
    let a = args.first().copied()?;
    let b = args.get(1).copied().unwrap_or(Value::NULL);
    let (x, y) = (a.double(), b.double());
    let pick = |low: bool| match (a, b) {
        (Value::Int(a), Value::Int(b)) => Value::Int(if low { a.min(b) } else { a.max(b) }),
        (Value::Long(a), Value::Long(b)) => Value::Long(if low { a.min(b) } else { a.max(b) }),
        (Value::Float(a), Value::Float(b)) => Value::Float(if low { a.min(b) } else { a.max(b) }),
        _ => Value::Double(if low { x.min(y) } else { x.max(y) }),
    };
    Some(match name {
        "sin" => Value::Double(x.sin()),
        "cos" => Value::Double(x.cos()),
        "tan" => Value::Double(x.tan()),
        "asin" => Value::Double(x.asin()),
        "acos" => Value::Double(x.acos()),
        "atan" => Value::Double(x.atan()),
        "atan2" => Value::Double(x.atan2(y)),
        "sqrt" => Value::Double(x.sqrt()),
        "exp" => Value::Double(x.exp()),
        "log" => Value::Double(x.ln()),
        "pow" => Value::Double(x.powf(y)),
        "hypot" => Value::Double(x.hypot(y)),
        "floor" => Value::Double(x.floor()),
        "ceil" => Value::Double(x.ceil()),
        "toRadians" => Value::Double(x.to_radians()),
        "toDegrees" => Value::Double(x.to_degrees()),
        "round" => match a {
            Value::Float(value) => Value::Int((value + 0.5).floor() as i32),
            _ => Value::Long((x + 0.5).floor() as i64),
        },
        "signum" => match a {
            Value::Float(0.0) => a,
            Value::Float(value) => Value::Float(value.signum()),
            _ if x == 0.0 => a,
            _ => Value::Double(x.signum()),
        },
        "abs" => match a {
            Value::Int(value) => Value::Int(value.wrapping_abs()),
            Value::Long(value) => Value::Long(value.wrapping_abs()),
            Value::Float(value) => Value::Float(value.abs()),
            _ => Value::Double(x.abs()),
        },
        "min" => pick(true),
        "max" => pick(false),
        "clamp" => {
            let top = args.get(2)?;
            match a {
                Value::Float(value) => Value::Float(value.max(b.float()).min(top.float())),
                Value::Int(value) => Value::Int(value.max(b.int()).min(top.int())),
                Value::Long(value) => {
                    let value = value.max(b.long()).min(top.long());
                    match b {
                        Value::Int(_) => Value::Int(value as i32),
                        _ => Value::Long(value),
                    }
                }
                _ => Value::Double(x.max(y).min(top.double())),
            }
        }
        "fma" => match a {
            Value::Float(value) => Value::Float(value.mul_add(b.float(), args.get(2)?.float())),
            _ => Value::Double(x.mul_add(y, args.get(2)?.double())),
        },
        "floorDiv" => Value::Int(a.int().checked_div_euclid(b.int())?),
        "floorMod" => Value::Int(a.int().checked_rem_euclid(b.int())?),
        "floatToIntBits" | "floatToRawIntBits" => Value::Int(a.float().to_bits() as i32),
        "intBitsToFloat" => Value::Float(f32::from_bits(a.int() as u32)),
        "doubleToLongBits" | "doubleToRawLongBits" => Value::Long(x.to_bits() as i64),
        "longBitsToDouble" => Value::Double(f64::from_bits(a.long() as u64)),
        "isNaN" => Value::Int(x.is_nan().into()),
        "isInfinite" => Value::Int(x.is_infinite().into()),
        "isFinite" => Value::Int(x.is_finite().into()),
        "compare" => Value::Int(x.partial_cmp(&y).map_or(0, |order| order as i32)),
        "sum" => match a {
            Value::Int(value) => Value::Int(value.wrapping_add(b.int())),
            Value::Long(value) => Value::Long(value.wrapping_add(b.long())),
            Value::Float(value) => Value::Float(value + b.float()),
            _ => Value::Double(x + y),
        },
        "bitCount" => Value::Int(a.int().count_ones() as i32),
        "numberOfLeadingZeros" => Value::Int(a.int().leading_zeros() as i32),
        "numberOfTrailingZeros" => Value::Int(a.int().trailing_zeros() as i32),
        "rotateLeft" => Value::Int(a.int().rotate_left(b.int() as u32)),
        _ => return None,
    })
}

fn is_number(owner: &str) -> bool {
    matches!(
        owner,
        "java/lang/Integer"
            | "java/lang/Float"
            | "java/lang/Double"
            | "java/lang/Long"
            | "java/lang/Short"
            | "java/lang/Byte"
            | "java/lang/Boolean"
            | "java/lang/Character"
            | "java/lang/Number"
    )
}

impl Vm {
    pub(super) fn note(&mut self, owner: &str, name: Sym, kind: Sym) -> Outcome {
        if cfg!(test) {
            self.report(format!("{owner}.{}{}", self.name(name), self.name(kind)));
        }
        Ok(Value::zero(self.shape(kind).result))
    }

    fn start(&mut self, id: Id, owner: &str, args: &[Value]) -> Outcome {
        let given = args.first().copied().unwrap_or(Value::NULL);
        let items = self.items(given);
        if let Some(shape) = self.start_shape(owner, args) {
            self.heap[id as usize] = shape;
            return Ok(Value::NULL);
        }
        let object = match owner.trim_end_matches("$Builder") {
            "java/util/Random" => Object::Random((given.long() ^ SEED_STEP) & SEED_MASK),
            "java/lang/StringBuilder" | "java/lang/StringBuffer" => {
                let text = self.text(given).map(|text| text.to_string());
                Object::Builder(text.unwrap_or_default())
            }
            own if own.contains("/atomic/Atomic") => Object::Cell(given),
            own if own.ends_with("/Pair") && args.len() == 2 => Object::Pair(given, args[1]),
            own if own.ends_with("Map") => Object::Map(Table::default()),
            own if own.ends_with("Set") => Object::Set(Table::default()),
            own if own.ends_with("List") || own.ends_with("Deque") => Object::List(items.clone()),
            _ => return Ok(Value::NULL),
        };
        let copies = matches!(object, Object::Map(_) | Object::Set(_));
        self.heap[id as usize] = object;
        if copies {
            self.pour(id, &items)?;
        }
        Ok(Value::NULL)
    }

    fn pour(&mut self, table: Id, items: &[Value]) -> Result<(), Fault> {
        for item in items {
            match self.heap[item.id() as usize] {
                Object::Pair(key, value) => self.insert(table, key, value)?,
                _ => self.insert(table, *item, *item)?,
            };
        }
        Ok(())
    }

    fn of_pairs(&mut self, args: &[Value]) -> Outcome {
        let map = self.put(Object::Map(Table::default()));
        for pair in args.chunks(2) {
            if let [key, value] = pair {
                self.insert(map, *key, *value)?;
            }
        }
        Ok(Value::Ref(map))
    }

    fn listed(&mut self, kind: Sym, args: &[Value]) -> Vec<Value> {
        let packed = args.len() == 1 && self.name(kind).starts_with("([");
        if packed {
            self.items(args[0])
        } else {
            args.to_vec()
        }
    }

    fn class_constants(&mut self, given: Value) -> Outcome {
        match self.heap[given.id() as usize] {
            Object::Class(class) => self.constants_of(class),
            _ => Ok(Value::NULL),
        }
    }

    pub(super) fn constants_of(&mut self, class: ClassId) -> Outcome {
        self.prepare(class);
        let own = self.name(self.classes[class].name);
        let array = self.sym(&format!("[L{own};"));
        let statics = &self.classes[class].statics;
        let found = statics.iter().find(|slot| slot.kind == array);
        Ok(found.map_or(Value::NULL, |slot| slot.value))
    }

    pub(super) fn foreign(
        &mut self,
        owner: ClassId,
        name: Sym,
        kind: Sym,
        args: &[Value],
    ) -> Outcome {
        let mut owner = owner;
        while self.classes[owner].known {
            match self.classes[owner].parent {
                Some(parent) => owner = parent,
                None => break,
            }
        }
        let home = self.name(self.classes[owner].name);
        let called = self.name(name);
        let first = args.first().copied().unwrap_or(Value::NULL);
        if &*called == "<init>" {
            if &*home == "java/lang/Enum" {
                if let Object::Instance(_, slots) = &mut self.heap[first.id() as usize]
                    && let [_, label, place] = args
                {
                    slots[..2].copy_from_slice(&[*label, *place]);
                }
                return Ok(Value::NULL);
            }
            if matches!(self.heap[first.id() as usize], Object::Plain(_)) && first.id() != 0 {
                return self.start(first.id(), &home, &args[1..]);
            }
            return Ok(Value::NULL);
        }
        if &*home == "java/lang/Math" || &*home == "java/lang/StrictMath" || is_number(&home) {
            if let Some(value) = math(&called, args) {
                return Ok(value);
            }
            match &*called {
                "valueOf" => {
                    if let Some(text) = self.text(first) {
                        let value = text.parse::<f64>().unwrap_or_default();
                        return Ok(self.boxed(Value::Double(value)));
                    }
                    return Ok(self.boxed(first));
                }
                "toString" => {
                    let text = self.describe(first)?;
                    return self.give(Object::Text(text.into()));
                }
                "hashCode" => return Ok(Value::Int(self.hash(first)?)),
                _ => {}
            }
        }
        match (&*home, &*called) {
            ("java/lang/System", "nanoTime" | "currentTimeMillis") => Ok(Value::Long(0)),
            ("java/lang/System", "arraycopy") => {
                let [from, start, to, place, count] = args else {
                    return Ok(Value::NULL);
                };
                let items = self.items(*from);
                let count = count.int().max(0) as usize;
                let copied = items.iter().skip(start.int().max(0) as usize).take(count);
                if let Object::Array(out) = &mut self.heap[to.id() as usize] {
                    let out = out.iter_mut().skip(place.int().max(0) as usize);
                    for (slot, item) in out.zip(copied) {
                        *slot = *item;
                    }
                }
                Ok(Value::NULL)
            }
            ("java/lang/String", "format") => {
                let at = usize::from(args.len() > 2);
                let pattern = self.text(args[at]).unwrap_or_default();
                self.filled(&pattern, args.get(at + 1).copied().unwrap_or(Value::NULL))
            }
            ("java/lang/String", "valueOf") => {
                let text = self.describe(first)?;
                self.give(Object::Text(text.into()))
            }
            ("java/lang/Enum", "valueOf") => {
                let constants = self.class_constants(first)?;
                for item in self.items(constants) {
                    let label = Value::Ref(item.id());
                    let own = self.describe_name(label);
                    if own.is_some() && own == self.text(args[1]) {
                        return Ok(item);
                    }
                }
                Ok(Value::NULL)
            }
            ("java/util/Objects", "equals") => Ok(Value::Int(self.equal(first, args[1])?.into())),
            ("org/apache/commons/lang3/ObjectUtils", "notEqual") => {
                Ok(Value::Int((!self.equal(first, args[1])?).into()))
            }
            ("java/util/Objects", "hash") => {
                let list = self.items(first);
                let list = self.put(Object::List(list));
                Ok(Value::Int(self.hash(Value::Ref(list))?))
            }
            ("java/util/Objects", "hashCode") => Ok(Value::Int(self.hash(first)?)),
            ("java/util/Objects", "requireNonNullElse") if first.id() == 0 => Ok(args[1]),
            ("java/util/Objects", "requireNonNull" | "requireNonNullElse")
            | ("org/apache/commons/lang3/Validate", "notNull") => Ok(first),
            ("java/util/Objects", "isNull") => Ok(Value::Int((first.id() == 0).into())),
            ("java/util/Objects", "nonNull") => Ok(Value::Int((first.id() != 0).into())),
            ("java/util/Arrays", "asList" | "stream") => {
                let items = self.items(first);
                self.give(Object::List(items))
            }
            ("java/util/Arrays", "setAll") => {
                for at in 0..self.items(first).len() {
                    let made = self.apply(args[1].id(), &[Value::Int(at as i32)])?;
                    if let Object::Array(items) = &mut self.heap[first.id() as usize] {
                        items[at] = made;
                    }
                }
                Ok(Value::NULL)
            }
            ("java/lang/System", "identityHashCode") => Ok(Value::Int(first.id() as i32)),
            ("java/util/Arrays", "fill") => {
                if let Object::Array(items) = &mut self.heap[first.id() as usize] {
                    items.fill(args[1]);
                }
                Ok(Value::NULL)
            }
            ("java/util/Arrays", "copyOf") => {
                let mut items = self.items(first);
                let zero = items.first().map_or(Value::NULL, |item| match item {
                    Value::Ref(_) => Value::NULL,
                    Value::Float(_) => Value::Float(0.0),
                    Value::Double(_) => Value::Double(0.0),
                    Value::Long(_) => Value::Long(0),
                    Value::Int(_) => Value::Int(0),
                });
                items.resize(args[1].int().clamp(0, 1 << 20) as usize, zero);
                self.give(Object::Array(items))
            }
            ("java/util/EnumSet", "allOf") => {
                let constants = self.class_constants(first)?;
                let items = self.items(constants);
                self.new_set(items)
            }
            ("java/util/EnumSet", "noneOf") => self.new_set(Vec::new()),
            ("java/util/EnumSet", "of") => {
                let mut items = args.to_vec();
                if let Some(last) = args.last().filter(|_| self.name(kind).contains(";[L")) {
                    items.pop();
                    items.extend(self.items(*last));
                }
                self.new_set(items)
            }
            ("java/util/stream/Collectors", _) => {
                let kind = match &*called {
                    "toMap" => "map",
                    "toSet" | "toUnmodifiableSet" => "set",
                    "joining" => "text",
                    _ => "list",
                };
                self.give(Object::Collector(kind, args.to_vec()))
            }
            (_, "toImmutableMap") => self.give(Object::Collector("map", args.to_vec())),
            (_, "toImmutableSet") => self.give(Object::Collector("set", Vec::new())),
            (_, "toImmutableList") => self.give(Object::Collector("list", Vec::new())),
            ("java/util/Optional", "of" | "ofNullable") => self.give(Object::Cell(first)),
            ("java/util/Optional", "empty") => self.give(Object::Cell(Value::NULL)),
            ("java/util/stream/IntStream", "range" | "rangeClosed") => {
                let end = args[1].int() + i32::from(&*called == "rangeClosed");
                let items = (first.int()..end.min(first.int() + 4096)).map(Value::Int);
                self.give(Object::List(items.collect()))
            }
            ("java/util/stream/Stream", "concat") => {
                let mut items = self.items(first);
                items.extend(self.items(args[1]));
                self.give(Object::List(items))
            }
            (_, "identity") => {
                let owner = self.class("java/util/function/Function");
                self.give(Object::Plain(owner))
            }
            ("java/util/Map", "entry") => self.give(Object::Pair(first, args[1])),
            (_, "of") if home.ends_with("/Pair") => self.give(Object::Pair(first, args[1])),
            ("com/google/common/collect/Iterables", "concat") => {
                let parts = self.listed(kind, args);
                let items = parts
                    .into_iter()
                    .flat_map(|part| self.items(part))
                    .collect();
                self.give(Object::List(items))
            }
            _ => self.collection(&home, &called, name, kind, args),
        }
    }

    pub(super) fn describe_name(&self, value: Value) -> Option<Arc<str>> {
        match &self.heap[value.id() as usize] {
            Object::Instance(_, slots) => self.text(*slots.first()?),
            _ => None,
        }
    }

    fn collection(
        &mut self,
        home: &str,
        called: &str,
        name: Sym,
        kind: Sym,
        args: &[Value],
    ) -> Outcome {
        let first = args.first().copied().unwrap_or(Value::NULL);
        let result = self.name(kind);
        let result = result.rsplit(')').next().unwrap_or_default();
        let made = result.trim_end_matches(';');
        let wrapped = ["unmodifiable", "synchronized"];
        if wrapped.iter().any(|prefix| called.starts_with(prefix)) {
            return Ok(first);
        }
        let map = home.ends_with("Map") || home.ends_with("Maps") || made.ends_with("Map");
        let sets = ["Set", "Sets", "Interners"];
        let set = sets.iter().any(|end| home.ends_with(end)) || made.ends_with("Set");
        let starts = [
            "of",
            "new",
            "copyOf",
            "builder",
            "empty",
            "singleton",
            "ofEntries",
            "create",
        ];
        if !starts.iter().any(|prefix| called.starts_with(prefix)) {
            return self.note(home, name, kind);
        }
        if map {
            return match args {
                [] => self.give(Object::Map(Table::default())),
                [only] => {
                    let items = self.items(*only);
                    let map = self.put(Object::Map(Table::default()));
                    self.pour(map, &items)?;
                    Ok(Value::Ref(map))
                }
                _ => self.of_pairs(args),
            };
        }
        let items = match (called, args) {
            ("copyOf", [only]) => self.items(*only),
            (_, [only]) if called.starts_with("new") => self.items(*only),
            _ => self.listed(kind, args),
        };
        if set {
            return self.new_set(items);
        }
        self.give(Object::List(items))
    }

    pub(super) fn native(&mut self, id: Id, name: Sym, kind: Sym, args: &[Value]) -> Outcome {
        let called = self.name(name);
        let own = args[0];
        let given = &args[1..];
        let first = given.first().copied().unwrap_or(Value::NULL);
        match &*called {
            "equals" => return Ok(Value::Int(self.equal(own, first)?.into())),
            "hashCode" => return Ok(Value::Int(self.hash(own)?)),
            "toString" => {
                let text = self.describe(own)?;
                return self.give(Object::Text(text.into()));
            }
            "getClass" | "getDeclaringClass" => {
                let class = match &self.heap[id as usize] {
                    Object::Instance(class, _) | Object::Plain(class) => *class,
                    _ => 0,
                };
                return Ok(self.mirror(class));
            }
            _ => {}
        }
        match self.heap[id as usize].clone() {
            Object::Instance(class, slots) => {
                let label = slots.first().copied().unwrap_or(Value::NULL);
                let place = slots.get(1).copied().unwrap_or(Value::Int(0));
                match &*called {
                    "name" => Ok(label),
                    "ordinal" => Ok(place),
                    "compareTo" => {
                        let other = match &self.heap[first.id() as usize] {
                            Object::Instance(_, slots) => slots.get(1).map_or(0, |at| at.int()),
                            _ => 0,
                        };
                        Ok(Value::Int(place.int() - other))
                    }
                    _ => {
                        let owner = self.name(self.classes[class].name);
                        self.note(&owner, name, kind)
                    }
                }
            }
            Object::Text(text) => self.on_text(&text, &called, name, kind, given),
            Object::Boxed(inner) => Ok(match &*called {
                "intValue" | "booleanValue" | "charValue" | "byteValue" | "shortValue" => {
                    match inner {
                        Value::Int(_) => inner,
                        _ => Value::Int(inner.double() as i32),
                    }
                }
                "floatValue" => Value::Float(inner.float()),
                "doubleValue" => Value::Double(inner.double()),
                "longValue" => Value::Long(inner.double() as i64),
                "compareTo" => {
                    let other = self.fit(first, b'D');
                    let order = inner.double().partial_cmp(&other.double());
                    Value::Int(order.map_or(0, |order| order as i32))
                }
                _ => return self.note("boxed", name, kind),
            }),
            Object::Array(items) => match &*called {
                "clone" => self.give(Object::Array(items)),
                _ => self.note("array", name, kind),
            },
            Object::Class(class) => match &*called {
                "getSuperclass" => match self.classes[class].parent {
                    Some(parent) => Ok(self.mirror(parent)),
                    None => Ok(Value::NULL),
                },
                "getEnumConstants" => self.class_constants(own),
                _ => self.note("class", name, kind),
            },
            Object::Pair(key, value) => match &*called {
                "getKey" | "getFirst" | "left" => Ok(key),
                "getValue" | "getSecond" | "right" => Ok(value),
                _ => self.note("pair", name, kind),
            },
            Object::Iter(items, at) => match &*called {
                "hasNext" => Ok(Value::Int((at < items.len()).into())),
                "next" | "nextInt" => {
                    if let Object::Iter(_, at) = &mut self.heap[id as usize] {
                        *at += 1;
                    }
                    items.get(at).copied().ok_or(Fault::Thrown)
                }
                _ => self.note("iterator", name, kind),
            },
            Object::Vector(vector) => self.on_vector(id, vector, &called, name, kind, given),
            Object::Spin(spin) => self.on_spin(id, spin, &called, name, kind, given),
            Object::Matrix(grid) => self.on_matrix(id, &grid, &called, name, kind, given),
            Object::Random(mut seed) => {
                let value = match &*called {
                    "nextInt" if given.is_empty() => Value::Int(next_bits(&mut seed, 32)),
                    "nextInt" => Value::Int(next_below(&mut seed, first.int())),
                    "nextFloat" => Value::Float(next_bits(&mut seed, 24) as f32 / (1 << 24) as f32),
                    "nextDouble" => Value::Double(next_double(&mut seed)),
                    "nextBoolean" => Value::Int(next_bits(&mut seed, 1)),
                    "nextGaussian" => Value::Double(next_gaussian(&mut seed)),
                    "nextLong" => {
                        let high = i64::from(next_bits(&mut seed, 32)) << 32;
                        Value::Long(high.wrapping_add(next_bits(&mut seed, 32).into()))
                    }
                    "setSeed" => {
                        seed = (first.long() ^ SEED_STEP) & SEED_MASK;
                        Value::NULL
                    }
                    _ => return self.note("random", name, kind),
                };
                self.heap[id as usize] = Object::Random(seed);
                Ok(value)
            }
            Object::Builder(mut text) => match &*called {
                "append" => {
                    let part = match self.shape(kind).params.first() {
                        Some(b'C') => char::from_u32(first.int() as u32)
                            .unwrap_or(' ')
                            .to_string(),
                        _ => self.describe(first)?,
                    };
                    text.push_str(&part);
                    self.heap[id as usize] = Object::Builder(text);
                    Ok(own)
                }
                "length" => Ok(Value::Int(text.len() as i32)),
                _ => self.note("builder", name, kind),
            },
            Object::Cell(inner) => self.on_cell(id, inner, &called, name, kind, given),
            Object::List(_) | Object::Map(_) | Object::Set(_) => {
                self.on_items(id, &called, name, kind, given)
            }
            Object::Lambda(_) | Object::Collector(..) => self.note("lambda", name, kind),
            Object::Tag(..) => match self.shape(kind).result {
                b'L' if self.gives(kind, "RenderShape") => Ok(self.member("RenderShape", "MODEL")),
                b'L' => Ok(own),
                result => Ok(Value::zero(result)),
            },
            Object::Plain(class) => {
                if matches!(&*called, "apply" | "applyAsInt") {
                    return Ok(first);
                }
                let owner = self.name(self.classes[class].name);
                if self.name(kind).ends_with(&format!(")L{owner};")) {
                    return Ok(own);
                }
                if &*called == "makeMap" {
                    return self.give(Object::Map(Table::default()));
                }
                self.note(&owner, name, kind)
            }
        }
    }

    fn gives(&mut self, kind: Sym, short: &str) -> bool {
        let class = self.home(short).map(|class| self.classes[class].name);
        class.is_some_and(|class| {
            let ending = format!(")L{};", self.name(class));
            self.name(kind).ends_with(&ending)
        })
    }

    fn on_text(
        &mut self,
        text: &str,
        called: &str,
        name: Sym,
        kind: Sym,
        given: &[Value],
    ) -> Outcome {
        let first = given.first().copied().unwrap_or(Value::NULL);
        let other = self.text(first).unwrap_or_default();
        let flag = |holds: bool| Ok(Value::Int(holds.into()));
        match called {
            "length" => Ok(Value::Int(text.encode_utf16().count() as i32)),
            "isEmpty" => flag(text.is_empty()),
            "charAt" => {
                let unit = text.encode_utf16().nth(first.int().max(0) as usize);
                Ok(Value::Int(unit.ok_or(Fault::Thrown)?.into()))
            }
            "startsWith" => flag(text.starts_with(&*other)),
            "endsWith" => flag(text.ends_with(&*other)),
            "contains" => flag(text.contains(&*other)),
            "equalsIgnoreCase" => flag(text.eq_ignore_ascii_case(&other)),
            "indexOf" => {
                let place = match first {
                    Value::Int(unit) => {
                        char::from_u32(unit as u32).and_then(|unit| text.find(unit))
                    }
                    _ => text.find(&*other),
                };
                Ok(Value::Int(place.map_or(-1, |place| place as i32)))
            }
            "compareTo" => Ok(Value::Int(text.cmp(&other) as i32)),
            "substring" => {
                let start = first.int().max(0) as usize;
                let end = given
                    .get(1)
                    .map_or(text.len(), |end| end.int().max(0) as usize);
                let part = text.get(start..end).ok_or(Fault::Thrown)?.into();
                self.give(Object::Text(part))
            }
            "concat" => self.give(Object::Text(format!("{text}{other}").into())),
            "formatted" => self.filled(text, first),
            "intern" => self.give(Object::Text(text.into())),
            "toLowerCase" => self.give(Object::Text(text.to_lowercase().into())),
            "toUpperCase" => self.give(Object::Text(text.to_uppercase().into())),
            "replace" => {
                let (from, to) = match given {
                    [Value::Int(from), Value::Int(to)] => {
                        let unit = |unit: i32| char::from_u32(unit as u32).unwrap_or(' ');
                        (unit(*from).to_string(), unit(*to).to_string())
                    }
                    [_, to] => (
                        other.to_string(),
                        self.text(*to).unwrap_or_default().to_string(),
                    ),
                    _ => return Err(Fault::Thrown),
                };
                self.give(Object::Text(text.replace(&from, &to).into()))
            }
            _ => self.note("text", name, kind),
        }
    }

    fn filled(&mut self, pattern: &str, values: Value) -> Outcome {
        let mut values = self.items(values).into_iter();
        let mut parts = pattern.split('%');
        let mut text = parts.next().unwrap_or_default().to_string();
        while let Some(part) = parts.next() {
            let Some(end) = part.find(|unit: char| unit.is_ascii_alphabetic()) else {
                text.push('%');
                text.push_str(parts.next().unwrap_or_default());
                continue;
            };
            let value = values.next().unwrap_or(Value::NULL);
            let shown = self.describe(value)?;
            let width = part[..end].trim_start_matches('0').parse().unwrap_or(0);
            text.push_str(&format!("{shown:0>width$}"));
            text.push_str(&part[end + 1..]);
        }
        self.give(Object::Text(text.into()))
    }

    fn on_cell(
        &mut self,
        id: Id,
        inner: Value,
        called: &str,
        name: Sym,
        kind: Sym,
        given: &[Value],
    ) -> Outcome {
        let first = given.first().copied().unwrap_or(Value::NULL);
        let empty = inner.id() == 0 && matches!(inner, Value::Ref(_));
        let result = self.shape(kind).result;
        let shown = if empty && result != b'L' {
            Value::zero(result)
        } else {
            inner
        };
        match called {
            "get" | "getPlain" | "orElseThrow" | "getAsInt" | "intValue" | "longValue" => Ok(shown),
            "isPresent" => Ok(Value::Int((!empty).into())),
            "isEmpty" => Ok(Value::Int(empty.into())),
            "orElse" => Ok(if empty { first } else { inner }),
            "orElseGet" => match empty {
                true => self.apply(first.id(), &[]),
                false => Ok(inner),
            },
            "ifPresent" => {
                if !empty {
                    self.apply(first.id(), &[inner])?;
                }
                Ok(Value::NULL)
            }
            "map" | "flatMap" | "filter" if empty => Ok(Value::Ref(id)),
            "map" => {
                let mapped = self.apply(first.id(), &[inner])?;
                self.give(Object::Cell(mapped))
            }
            "flatMap" => self.apply(first.id(), &[inner]),
            "set" | "lazySet" | "setPlain" | "getAndSet" => {
                self.heap[id as usize] = Object::Cell(first);
                Ok(shown)
            }
            "compareAndSet" => {
                let shown = match (empty, first) {
                    (true, Value::Long(_)) => Value::Long(0),
                    (true, Value::Int(_)) => Value::Int(0),
                    _ => inner,
                };
                let holds = self.equal(shown, first)?;
                if holds {
                    self.heap[id as usize] = Object::Cell(given[1]);
                }
                Ok(Value::Int(holds.into()))
            }
            "incrementAndGet" | "getAndIncrement" => {
                let next = match shown {
                    Value::Long(value) => Value::Long(value + 1),
                    _ => Value::Int(shown.int() + 1),
                };
                self.heap[id as usize] = Object::Cell(next);
                Ok(if called == "incrementAndGet" {
                    next
                } else {
                    shown
                })
            }
            _ => self.note("cell", name, kind),
        }
    }

    fn on_items(&mut self, id: Id, called: &str, name: Sym, kind: Sym, given: &[Value]) -> Outcome {
        let own = Value::Ref(id);
        let first = given.first().copied().unwrap_or(Value::NULL);
        let second = given.get(1).copied().unwrap_or(Value::NULL);
        let shape = self.shape(kind);
        let chained = self.name(kind).ends_with("Builder;");
        let keyed = matches!(self.heap[id as usize], Object::Map(_));
        let listed = matches!(self.heap[id as usize], Object::List(_));
        let done = |value: Value| Ok(if chained { own } else { value });
        match called {
            "build" | "buildOrThrow" | "buildKeepingLast" | "stream" | "asList" | "sequential"
            | "parallelStream" | "boxed" | "sorted" | "distinct" | "unordered" | "reversed" => {
                return Ok(own);
            }
            "size" | "count" => {
                let size = self.items(own).len();
                return Ok(match shape.result {
                    b'J' => Value::Long(size as i64),
                    _ => Value::Int(size as i32),
                });
            }
            "isEmpty" => return Ok(Value::Int(self.items(own).is_empty().into())),
            "iterator" | "listIterator" => {
                let items = self.items(own);
                return self.give(Object::Iter(items, 0));
            }
            "clear" => {
                match &mut self.heap[id as usize] {
                    Object::List(items) => items.clear(),
                    Object::Map(table) | Object::Set(table) => table.0.clear(),
                    _ => {}
                }
                return Ok(Value::NULL);
            }
            _ => {}
        }
        if keyed {
            return match called {
                "put" => {
                    let old = match (first, second) {
                        (Value::Ref(_), Value::Ref(_)) => self.insert(id, first, second)?,
                        _ => {
                            let (key, value) = (self.boxed(first), self.boxed(second));
                            self.insert(id, key, value)?
                        }
                    };
                    done(old)
                }
                "get" | "getOrDefault" | "getFloat" | "getInt" | "apply" | "applyAsInt" => {
                    let key = self.boxed(first);
                    let found = self.lookup(id, key)?;
                    let rest = self.table(id).and_then(|table| table.1);
                    let found = found.or(rest).unwrap_or(second);
                    Ok(self.fit(found, shape.result))
                }
                "defaultReturnValue" => {
                    if let Some(table) = self.table(id) {
                        table.1 = Some(first);
                    }
                    Ok(Value::NULL)
                }
                "containsKey" => {
                    let key = self.boxed(first);
                    Ok(Value::Int(self.lookup(id, key)?.is_some().into()))
                }
                "putAll" => {
                    let items = self.items(first);
                    self.pour(id, &items)?;
                    done(Value::NULL)
                }
                "putIfAbsent" => match self.lookup(id, first)? {
                    Some(found) => Ok(found),
                    None => self.insert(id, first, second),
                },
                "computeIfAbsent" => match self.lookup(id, first)? {
                    Some(found) => Ok(found),
                    None => {
                        let made = self.apply(second.id(), &[first])?;
                        self.insert(id, first, made)?;
                        Ok(made)
                    }
                },
                "remove" => {
                    let (_, at) = self.seek(id, first)?;
                    let entry = at.and_then(|at| self.table(id).map(|table| table.0.remove(at)));
                    Ok(entry.map_or(Value::NULL, |(_, _, value)| value))
                }
                "keySet" | "values" | "entrySet" => {
                    let pairs = self.items(own);
                    let mut items = Vec::with_capacity(pairs.len());
                    for pair in pairs {
                        items.push(match (&self.heap[pair.id() as usize], called) {
                            (Object::Pair(key, _), "keySet") => *key,
                            (Object::Pair(_, value), "values") => *value,
                            _ => pair,
                        });
                    }
                    self.give(Object::List(items))
                }
                "forEach" => {
                    for pair in self.items(own) {
                        if let Object::Pair(key, value) = self.heap[pair.id() as usize] {
                            self.apply(first.id(), &[key, value])?;
                        }
                    }
                    Ok(Value::NULL)
                }
                _ => self.note("map", name, kind),
            };
        }
        match called {
            "add" | "addLast" if listed && given.len() == 2 => {
                if let Object::List(items) = &mut self.heap[id as usize] {
                    let at = (first.int().max(0) as usize).min(items.len());
                    items.insert(at, second);
                }
                Ok(Value::NULL)
            }
            "add" | "addLast" | "addFirst" | "push" | "accept" if listed => {
                let mut added = vec![first];
                if self.name(kind).starts_with("([") {
                    added = self.items(first);
                }
                if let Object::List(items) = &mut self.heap[id as usize] {
                    if matches!(called, "addFirst" | "push") {
                        items.insert(0, first);
                    } else {
                        items.extend(added);
                    }
                }
                done(Value::Int(1))
            }
            "add" => {
                self.insert(id, first, first)?;
                done(Value::Int(1))
            }
            "addAll" => {
                let more = self.items(first);
                match &mut self.heap[id as usize] {
                    Object::List(items) => items.extend(more),
                    _ => self.pour(id, &more)?,
                }
                done(Value::Int(1))
            }
            "contains" if !listed => Ok(Value::Int(self.lookup(id, first)?.is_some().into())),
            "intern" => match self.lookup(id, first)? {
                Some(found) => Ok(found),
                None => {
                    self.insert(id, first, first)?;
                    Ok(first)
                }
            },
            "contains" | "indexOf" => {
                let mut place = -1;
                for (at, item) in self.items(own).into_iter().enumerate() {
                    if self.equal(first, item)? {
                        place = at as i32;
                        break;
                    }
                }
                Ok(Value::Int(match called {
                    "contains" => (place >= 0).into(),
                    _ => place,
                }))
            }
            "remove" if !listed => {
                let (_, at) = self.seek(id, first)?;
                if let (Some(at), Some(table)) = (at, self.table(id)) {
                    table.0.remove(at);
                }
                Ok(Value::Int(at.is_some().into()))
            }
            "get" | "getInt" | "getFloat" => {
                let place = usize::try_from(first.int()).map_err(|_| Fault::Thrown)?;
                let item = self.items(own).get(place).copied().ok_or(Fault::Thrown)?;
                Ok(self.fit(item, shape.result))
            }
            "getFirst" | "getLast" | "findFirst" | "findAny" | "removeFirst" | "removeLast" => {
                let items = self.items(own);
                let last = matches!(called, "getLast" | "removeLast");
                let item = if last { items.last() } else { items.first() }.copied();
                if called.starts_with("find") {
                    return self.give(Object::Cell(item.unwrap_or(Value::NULL)));
                }
                if let Object::List(items) = &mut self.heap[id as usize]
                    && called.starts_with("remove")
                    && !items.is_empty()
                {
                    let at = if last { items.len() - 1 } else { 0 };
                    items.remove(at);
                }
                item.ok_or(Fault::Thrown)
            }
            "set" => {
                let place = usize::try_from(first.int()).map_err(|_| Fault::Thrown)?;
                match &mut self.heap[id as usize] {
                    Object::List(items) if place < items.len() => {
                        Ok(std::mem::replace(&mut items[place], second))
                    }
                    _ => Err(Fault::Thrown),
                }
            }
            "toArray" => {
                let items = self.items(own);
                self.give(Object::Array(items))
            }
            "toList" => {
                let items = self.items(own);
                self.give(Object::List(items))
            }
            "forEach" | "peek" => {
                for item in self.items(own) {
                    self.apply(first.id(), &[item])?;
                }
                Ok(if shape.result == b'V' {
                    Value::NULL
                } else {
                    own
                })
            }
            "map" | "mapToObj" | "mapToInt" | "mapToDouble" => {
                let mut mapped = Vec::new();
                for item in self.items(own) {
                    mapped.push(self.apply(first.id(), &[item])?);
                }
                self.give(Object::List(mapped))
            }
            "flatMap" | "mapMulti" => {
                let mut mapped = Vec::new();
                for item in self.items(own) {
                    let inner = self.apply(first.id(), &[item])?;
                    mapped.extend(self.items(inner));
                }
                self.give(Object::List(mapped))
            }
            "filter" | "anyMatch" | "allMatch" | "noneMatch" | "removeIf" => {
                let items = self.items(own);
                let mut kept = Vec::new();
                for item in items.iter().copied() {
                    let holds = self.apply(first.id(), &[item])?;
                    if self.truth(holds) {
                        kept.push(item);
                    }
                }
                match called {
                    "filter" => self.give(Object::List(kept)),
                    "anyMatch" => Ok(Value::Int((!kept.is_empty()).into())),
                    "allMatch" => Ok(Value::Int((kept.len() == items.len()).into())),
                    "noneMatch" => Ok(Value::Int(kept.is_empty().into())),
                    _ => Ok(Value::Int(0)),
                }
            }
            "collect" => self.collect(own, first),
            _ => self.note("items", name, kind),
        }
    }

    fn collect(&mut self, from: Value, collector: Value) -> Outcome {
        let items = self.items(from);
        let Object::Collector(kind, args) = self.heap[collector.id() as usize].clone() else {
            return self.give(Object::List(items));
        };
        match (kind, &*args) {
            ("map", [key, value, ..]) => {
                let map = self.put(Object::Map(Table::default()));
                for item in items {
                    let entry = [key, value].map(|part| part.id());
                    let made = self.apply(entry[0], &[item])?;
                    let held = self.apply(entry[1], &[item])?;
                    self.insert(map, made, held)?;
                }
                Ok(Value::Ref(map))
            }
            ("set", _) => self.new_set(items),
            _ => self.give(Object::List(items)),
        }
    }
}
