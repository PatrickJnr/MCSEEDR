mod class;
mod door;
mod library;
pub(crate) mod names;
mod run;
pub(crate) mod space;

use class::{Bootstrap, ClassFile, Code, Constant, STATIC};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::io::{Read, Seek};
use std::sync::Arc;

const CLASS_FUEL: u64 = 4_000_000;
const DEEPEST: u32 = 160;

pub(crate) type Id = u32;
pub(crate) type ClassId = usize;
type Sym = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Value {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Ref(Id),
}

impl Value {
    pub(crate) const NULL: Self = Self::Ref(0);

    fn zero(kind: u8) -> Self {
        match kind {
            b'I' | b'Z' | b'B' | b'S' | b'C' => Self::Int(0),
            b'J' => Self::Long(0),
            b'F' => Self::Float(0.0),
            b'D' => Self::Double(0.0),
            _ => Self::NULL,
        }
    }

    fn wide(self) -> bool {
        matches!(self, Self::Long(_) | Self::Double(_))
    }

    pub(crate) fn id(self) -> Id {
        match self {
            Self::Ref(id) => id,
            _ => 0,
        }
    }

    pub(crate) fn int(self) -> i32 {
        match self {
            Self::Int(value) => value,
            _ => 0,
        }
    }

    pub(crate) fn float(self) -> f32 {
        match self {
            Self::Float(value) => value,
            Self::Double(value) => value as f32,
            Self::Int(value) => value as f32,
            _ => 0.0,
        }
    }

    fn double(self) -> f64 {
        match self {
            Self::Double(value) => value,
            Self::Float(value) => value.into(),
            Self::Int(value) => value.into(),
            Self::Long(value) => value as f64,
            Self::Ref(_) => 0.0,
        }
    }

    pub(crate) fn long(self) -> i64 {
        match self {
            Self::Long(value) => value,
            Self::Int(value) => value.into(),
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    Thrown,
    Fuel,
}

pub(crate) type Outcome = Result<Value, Fault>;

#[derive(Debug, Default, Clone)]
struct Table(Vec<(i32, Value, Value)>, Option<Value>);

#[derive(Debug)]
struct Lambda {
    method: Sym,
    api: ClassId,
    mode: u8,
    owner: ClassId,
    name: Sym,
    kind: Sym,
    held: Vec<Value>,
}

#[derive(Debug, Clone)]
enum Object {
    Plain(ClassId),
    Instance(ClassId, Vec<Value>),
    Array(Vec<Value>),
    Text(Arc<str>),
    Boxed(Value),
    Class(ClassId),
    List(Vec<Value>),
    Map(Table),
    Set(Table),
    Pair(Value, Value),
    Iter(Vec<Value>, usize),
    Lambda(Arc<Lambda>),
    Collector(&'static str, Vec<Value>),
    Vector([f32; 3]),
    Spin([f32; 4]),
    Matrix(Box<[f32; 16]>),
    Tag(&'static str, Vec<Value>),
    Random(i64),
    Builder(String),
    Cell(Value),
}

#[derive(Debug, Clone, Copy)]
enum Link {
    Slot(usize),
    Static(ClassId, usize),
    Method(ClassId, Sym, Sym),
    Foreign(Sym, u8),
}

#[derive(Debug)]
struct Shape {
    params: Vec<u8>,
    result: u8,
}

#[derive(Debug)]
struct Slot {
    name: Sym,
    kind: Sym,
    value: Value,
}

#[derive(Debug)]
struct Method {
    name: Sym,
    kind: Sym,
    code: Option<Code>,
    hook: Option<(&'static str, Hook)>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Call {
    pub(crate) label: &'static str,
    class: ClassId,
    method: usize,
}

pub(crate) type Hook = fn(&mut Vm, Call, &[Value]) -> Outcome;

type Found = Option<(ClassId, usize)>;

#[derive(Debug, Default)]
struct Class {
    name: Sym,
    known: bool,
    ready: bool,
    parent: Option<ClassId>,
    interfaces: Vec<ClassId>,
    constants: Arc<[Constant]>,
    bootstraps: Arc<[Bootstrap]>,
    slots: Vec<Slot>,
    statics: Vec<Slot>,
    methods: Vec<Method>,
    links: Vec<Option<Link>>,
    found: FxHashMap<(Sym, Sym), Found>,
    mirror: Id,
}

pub(crate) type Source = Box<dyn Fn(&str) -> Option<Vec<u8>> + Send>;

pub(crate) fn unpack(jar: impl Read + Seek + Send + 'static) -> Option<(Vec<String>, Source)> {
    let archive = zip::ZipArchive::new(jar).ok()?;
    let names = archive.file_names().flatten();
    let files = names.map(|name| name.into_owned()).collect();
    let archive = RefCell::new(archive);
    let source = move |name: &str| {
        let mut archive = archive.borrow_mut();
        let mut file = archive.by_name(name).ok()?;
        let mut data = Vec::new();
        file.read_to_end(&mut data).ok()?;
        Some(data)
    };
    Some((files, Box::new(source)))
}

pub(crate) struct Vm {
    source: Source,
    pub(crate) names: names::Names,
    doors: door::Doors,
    syms_text: Vec<Arc<str>>,
    syms: FxHashMap<Arc<str>, Sym>,
    shapes: FxHashMap<Sym, Arc<Shape>>,
    classes: Vec<Class>,
    class_ids: FxHashMap<Sym, ClassId>,
    literals: FxHashMap<Sym, Id>,
    heap: Vec<Object>,
    spare: Vec<Id>,
    fuel: u64,
    depth: u32,
    pub(crate) reports: std::collections::BTreeMap<String, u32>,
    pub(crate) stage: crate::zoo::Stage,
}

impl Vm {
    pub(crate) fn new(names: names::Names, source: Source) -> Self {
        let mut vm = Self {
            source,
            names,
            doors: door::Doors::default(),
            syms_text: Vec::new(),
            syms: FxHashMap::default(),
            shapes: FxHashMap::default(),
            classes: Vec::new(),
            class_ids: FxHashMap::default(),
            literals: FxHashMap::default(),
            heap: Vec::new(),
            spare: Vec::new(),
            fuel: 0,
            depth: 0,
            reports: std::collections::BTreeMap::new(),
            stage: crate::zoo::Stage::default(),
        };
        let nothing = vm.class("java/lang/Object");
        vm.heap.push(Object::Plain(nothing));
        vm
    }

    fn report(&mut self, text: String) {
        *self.reports.entry(text).or_default() += 1;
    }

    pub(crate) fn file(&self, path: &str) -> Option<Vec<u8>> {
        (self.source)(path)
    }

    fn sym(&mut self, text: &str) -> Sym {
        if let Some(sym) = self.syms.get(text) {
            return *sym;
        }
        let (text, sym): (Arc<str>, _) = (text.into(), self.syms_text.len() as Sym);
        self.syms_text.push(text.clone());
        self.syms.insert(text, sym);
        sym
    }

    fn name(&self, sym: Sym) -> Arc<str> {
        self.syms_text[sym as usize].clone()
    }

    fn shape(&mut self, kind: Sym) -> Arc<Shape> {
        if let Some(shape) = self.shapes.get(&kind) {
            return shape.clone();
        }
        let text = self.name(kind);
        let (inside, result) = text.rsplit_once(')').unwrap_or(("(", "V"));
        let mut params = Vec::new();
        let mut rest = inside.trim_start_matches('(').as_bytes();
        while let Some(first) = rest.first() {
            let element = rest.iter().position(|part| *part != b'[').unwrap_or(0);
            let size = match rest.get(element) {
                Some(b'L') => rest.iter().position(|part| *part == b';').unwrap_or(0) + 1,
                _ => element + 1,
            };
            params.push(*first);
            rest = &rest[size.min(rest.len())..];
        }
        let shape = Arc::new(Shape {
            params,
            result: result.bytes().next().unwrap_or(b'V'),
        });
        self.shapes.insert(kind, shape.clone());
        shape
    }

    pub(crate) fn class(&mut self, name: &str) -> ClassId {
        let sym = self.sym(name);
        if let Some(id) = self.class_ids.get(&sym) {
            return *id;
        }
        let id = self.classes.len();
        self.class_ids.insert(sym, id);
        self.classes.push(Class {
            name: sym,
            ready: true,
            ..Class::default()
        });
        if name == "java/lang/Enum" {
            let kinds = [
                ("name", "Ljava/lang/String;", Value::NULL),
                ("ordinal", "I", Value::Int(0)),
            ];
            self.classes[id].slots = kinds
                .map(|(name, kind, value)| Slot {
                    name: self.sym(name),
                    kind: self.sym(kind),
                    value,
                })
                .into();
            return id;
        }
        let outside = [
            "java/",
            "[",
            "com/google/",
            "org/",
            "it/unimi/",
            "com/mojang/serialization/",
        ];
        if outside.iter().any(|prefix| name.starts_with(prefix)) {
            return id;
        }
        let file = self.file(&format!("{name}.class"));
        let file = file.and_then(|bytes| ClassFile::read(&bytes));
        if let Some(file) = file {
            self.link(id, file);
        }
        id
    }

    fn link(&mut self, id: ClassId, file: ClassFile) {
        let parent = file.parent.as_deref().map(|name| self.class(name));
        let interfaces = file.interfaces.iter().map(|name| self.class(name));
        let interfaces = interfaces.collect();
        let mut slots: Vec<Slot> = Vec::new();
        if let Some(parent) = parent {
            let inherited = &self.classes[parent].slots;
            slots.extend(inherited.iter().map(|slot| Slot { ..*slot }));
        }
        let mut statics = Vec::new();
        for field in &file.fields {
            let kind = field.kind.bytes().next().unwrap_or(b'L');
            let value = field
                .value
                .and_then(|at| match file.constants.get(usize::from(at))? {
                    Constant::Int(value) => Some(Value::Int(*value)),
                    Constant::Float(value) => Some(Value::Float(*value)),
                    Constant::Long(value) => Some(Value::Long(*value)),
                    Constant::Double(value) => Some(Value::Double(*value)),
                    _ => {
                        let text = class::text(&file.constants, at)?;
                        Some(Value::Ref(self.literal(&text)))
                    }
                });
            let slot = Slot {
                name: self.sym(&field.name),
                kind: self.sym(&field.kind),
                value: value.unwrap_or(Value::zero(kind)),
            };
            if field.access & STATIC != 0 {
                statics.push(slot);
            } else {
                slots.push(slot);
            }
        }
        let methods = file.methods.into_iter().map(|method| Method {
            name: self.sym(&method.name),
            kind: self.sym(&method.kind),
            code: method.code,
            hook: None,
        });
        let methods = methods.collect();
        self.classes[id] = Class {
            name: self.classes[id].name,
            known: true,
            ready: false,
            parent,
            interfaces,
            links: vec![None; file.constants.len()],
            constants: file.constants.into(),
            bootstraps: file.bootstraps.into(),
            slots,
            statics,
            methods,
            found: FxHashMap::default(),
            mirror: 0,
        };
    }

    fn prepare(&mut self, class: ClassId) {
        if std::mem::replace(&mut self.classes[class].ready, true) {
            return;
        }
        if let Some(parent) = self.classes[class].parent {
            self.prepare(parent);
        }
        let start = self.sym("<clinit>");
        let methods = &self.classes[class].methods;
        if let Some(method) = methods.iter().position(|method| method.name == start) {
            let whole = self.fuel;
            let share = whole.min(CLASS_FUEL);
            self.fuel = share;
            let _ = self.run(class, method, &[]);
            self.fuel = whole - (share - self.fuel);
        }
    }

    fn find(&mut self, class: ClassId, name: Sym, kind: Sym) -> Found {
        if let Some(found) = self.classes[class].found.get(&(name, kind)) {
            return *found;
        }
        let own = self.classes[class].methods.iter().position(|method| {
            (method.name, method.kind) == (name, kind)
                && (method.code.is_some() || method.hook.is_some())
        });
        let mut found = own.map(|method| (class, method));
        if found.is_none()
            && let Some(parent) = self.classes[class].parent
        {
            found = self.find(parent, name, kind);
        }
        if found.is_none() {
            for api in self.classes[class].interfaces.clone() {
                found = self.find(api, name, kind);
                if found.is_some() {
                    break;
                }
            }
        }
        self.classes[class].found.insert((name, kind), found);
        found
    }

    pub(crate) fn is_a(&self, class: ClassId, wanted: ClassId) -> bool {
        let own = &self.classes[class];
        class == wanted
            || own.parent.is_some_and(|parent| self.is_a(parent, wanted))
            || own.interfaces.iter().any(|api| self.is_a(*api, wanted))
    }

    fn put(&mut self, object: Object) -> Id {
        if let Some(id) = self.spare.pop() {
            self.heap[id as usize] = object;
            return id;
        }
        self.heap.push(object);
        (self.heap.len() - 1) as Id
    }

    pub(crate) fn load(&self) -> usize {
        self.heap.len() - self.spare.len()
    }

    pub(crate) fn sweep(&mut self, keep: Vec<Value>) -> Vec<bool> {
        let mut alive = vec![false; self.heap.len()];
        let mut queue: Vec<Id> = keep.into_iter().map(Value::id).collect();
        queue.push(0);
        queue.extend(self.literals.values());
        for class in &self.classes {
            let slots = class.statics.iter().chain(&class.slots);
            queue.push(class.mirror);
            queue.extend(slots.map(|slot| slot.value.id()));
        }
        while let Some(id) = queue.pop() {
            if std::mem::replace(&mut alive[id as usize], true) {
                continue;
            }
            let mut reach = |values: &[Value]| queue.extend(values.iter().map(|value| value.id()));
            match &self.heap[id as usize] {
                Object::Instance(_, values)
                | Object::Array(values)
                | Object::List(values)
                | Object::Iter(values, _)
                | Object::Collector(_, values)
                | Object::Tag(_, values) => reach(values),
                Object::Boxed(value) | Object::Cell(value) => reach(&[*value]),
                Object::Pair(key, value) => reach(&[*key, *value]),
                Object::Lambda(lambda) => reach(&lambda.held),
                Object::Map(table) | Object::Set(table) => {
                    for (_, key, value) in &table.0 {
                        reach(&[*key, *value]);
                    }
                    reach(table.1.as_slice());
                }
                Object::Plain(_)
                | Object::Text(_)
                | Object::Class(_)
                | Object::Vector(_)
                | Object::Spin(_)
                | Object::Matrix(_)
                | Object::Random(_)
                | Object::Builder(_) => {}
            }
        }
        self.spare.clear();
        for (id, alive) in alive.iter().enumerate() {
            if !alive {
                self.heap[id] = Object::Plain(0);
                self.spare.push(id as Id);
            }
        }
        alive
    }

    fn give(&mut self, object: Object) -> Outcome {
        Ok(Value::Ref(self.put(object)))
    }

    fn mirror(&mut self, class: ClassId) -> Value {
        if self.classes[class].mirror == 0 {
            self.classes[class].mirror = self.put(Object::Class(class));
        }
        Value::Ref(self.classes[class].mirror)
    }

    fn literal(&mut self, text: &str) -> Id {
        let sym = self.sym(text);
        if let Some(id) = self.literals.get(&sym) {
            return *id;
        }
        let id = self.put(Object::Text(self.syms_text[sym as usize].clone()));
        self.literals.insert(sym, id);
        id
    }

    fn create(&mut self, class: ClassId) -> Id {
        self.prepare(class);
        let found = &self.classes[class];
        let object = if found.known {
            Object::Instance(class, found.slots.iter().map(|slot| slot.value).collect())
        } else {
            Object::Plain(class)
        };
        self.put(object)
    }

    fn invoke(&mut self, class: ClassId, method: usize, args: &[Value]) -> Outcome {
        self.prepare(class);
        self.run(class, method, args)
    }

    fn call(&mut self, owner: ClassId, name: Sym, kind: Sym, args: &[Value]) -> Outcome {
        if let Some((class, method)) = self.find(owner, name, kind) {
            return self.invoke(class, method, args);
        }
        self.foreign(owner, name, kind, args)
    }

    fn construct(&mut self, owner: ClassId, kind: Sym, args: &[Value]) -> Outcome {
        let name = self.sym("<init>");
        self.call(owner, name, kind, args)
    }

    fn send(&mut self, name: Sym, kind: Sym, args: &[Value]) -> Outcome {
        let id = args.first().map_or(0, |value| value.id());
        if id == 0 {
            return Ok(Value::zero(self.shape(kind).result));
        }
        match &self.heap[id as usize] {
            Object::Instance(class, _) => {
                if let Some((class, method)) = self.find(*class, name, kind) {
                    return self.invoke(class, method, args);
                }
            }
            Object::Lambda(lambda) => {
                let lambda = lambda.clone();
                if lambda.method == name {
                    let result = self.apply(id, &args[1..])?;
                    let wanted = self.shape(kind).result;
                    return Ok(self.fit(result, wanted));
                }
                if let Some((class, method)) = self.find(lambda.api, name, kind) {
                    return self.invoke(class, method, args);
                }
            }
            _ => {}
        }
        self.native(id, name, kind, args)
    }

    fn fit(&mut self, value: Value, kind: u8) -> Value {
        let primitive = !matches!(kind, b'L' | b'[' | b'V');
        match value {
            Value::Ref(id) if primitive => match self.heap[id as usize] {
                Object::Boxed(inner) => self.widen(inner, kind),
                _ => Value::zero(kind),
            },
            Value::Ref(_) => value,
            _ if primitive => self.widen(value, kind),
            _ if kind == b'V' => value,
            _ => Value::Ref(self.put(Object::Boxed(value))),
        }
    }

    fn widen(&self, value: Value, kind: u8) -> Value {
        match kind {
            b'F' => Value::Float(value.float()),
            b'D' => Value::Double(value.double()),
            b'J' => Value::Long(value.long()),
            _ => value,
        }
    }

    pub(crate) fn apply(&mut self, function: Id, args: &[Value]) -> Outcome {
        match &self.heap[function as usize] {
            Object::Lambda(lambda) => {
                let lambda = lambda.clone();
                let mut all: Vec<Value> = lambda.held.iter().chain(args).copied().collect();
                let shape = self.shape(lambda.kind);
                let own = usize::from(!matches!(lambda.mode, 6 | 8));
                for (value, kind) in all.iter_mut().skip(own).zip(&shape.params) {
                    *value = self.fit(*value, *kind);
                }
                match lambda.mode {
                    6 => {
                        self.prepare(lambda.owner);
                        self.call(lambda.owner, lambda.name, lambda.kind, &all)
                    }
                    7 => self.call(lambda.owner, lambda.name, lambda.kind, &all),
                    8 => {
                        let object = Value::Ref(self.create(lambda.owner));
                        all.insert(0, object);
                        self.construct(lambda.owner, lambda.kind, &all)?;
                        Ok(object)
                    }
                    _ => self.send(lambda.name, lambda.kind, &all),
                }
            }
            Object::Instance(class, _) => {
                let class = *class;
                let usual = [
                    "apply",
                    "accept",
                    "test",
                    "get",
                    "applyAsInt",
                    "applyAsFloat",
                    "run",
                ];
                for name in usual {
                    let name = self.sym(name);
                    let mut at = Some(class);
                    while let Some(owner) = at {
                        let kinds: Vec<Sym> = self.classes[owner]
                            .methods
                            .iter()
                            .filter(|method| method.name == name && method.code.is_some())
                            .map(|method| method.kind)
                            .collect();
                        for kind in kinds {
                            if self.shape(kind).params.len() == args.len() {
                                let mut all = vec![Value::Ref(function)];
                                all.extend_from_slice(args);
                                return self.send(name, kind, &all);
                            }
                        }
                        at = self.classes[owner].parent;
                    }
                }
                Ok(Value::NULL)
            }
            _ => Ok(args.first().copied().unwrap_or(Value::NULL)),
        }
    }

    fn truth(&self, value: Value) -> bool {
        match value {
            Value::Ref(id) => match self.heap[id as usize] {
                Object::Boxed(inner) => inner.int() != 0,
                _ => false,
            },
            _ => value.int() != 0,
        }
    }

    fn equal(&mut self, a: Value, b: Value) -> Result<bool, Fault> {
        let (Value::Ref(left), Value::Ref(right)) = (a, b) else {
            return Ok(a == b);
        };
        if left == right {
            return Ok(true);
        }
        if left == 0 || right == 0 {
            return Ok(false);
        }
        match (&self.heap[left as usize], &self.heap[right as usize]) {
            (Object::Text(left), Object::Text(right)) => Ok(left == right),
            (Object::Boxed(left), Object::Boxed(right)) => Ok(left == right),
            (Object::Class(left), Object::Class(right)) => Ok(left == right),
            (Object::Vector(left), Object::Vector(right)) => Ok(left == right),
            (Object::Spin(left), Object::Spin(right)) => Ok(left == right),
            (Object::Matrix(left), Object::Matrix(right)) => Ok(left == right),
            (Object::List(left), Object::List(right)) => {
                let (left, right) = (left.clone(), right.clone());
                if left.len() != right.len() {
                    return Ok(false);
                }
                for (a, b) in left.into_iter().zip(right) {
                    if !self.equal(a, b)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            (Object::Instance(class, _), _) => {
                let class = *class;
                let (name, kind) = (self.sym("equals"), self.sym("(Ljava/lang/Object;)Z"));
                match self.find(class, name, kind) {
                    Some((class, method)) => Ok(self.invoke(class, method, &[a, b])?.int() != 0),
                    None => Ok(false),
                }
            }
            _ => Ok(false),
        }
    }

    fn hash(&mut self, value: Value) -> Result<i32, Fault> {
        let id = match value {
            Value::Ref(id) => id,
            Value::Int(value) => return Ok(value),
            Value::Float(value) => return Ok(value.to_bits() as i32),
            Value::Long(value) => return Ok((value ^ (value as u64 >> 32) as i64) as i32),
            Value::Double(value) => {
                let bits = value.to_bits();
                return Ok((bits ^ bits >> 32) as i32);
            }
        };
        match &self.heap[id as usize] {
            Object::Text(text) => Ok(text.encode_utf16().fold(0i32, |hash, unit| {
                hash.wrapping_mul(31).wrapping_add(unit.into())
            })),
            Object::Boxed(inner) => self.hash(*inner),
            Object::List(items) => {
                let mut hash = 1i32;
                for item in items.clone() {
                    hash = hash.wrapping_mul(31).wrapping_add(self.hash(item)?);
                }
                Ok(hash)
            }
            Object::Instance(class, _) => {
                let class = *class;
                let (name, kind) = (self.sym("hashCode"), self.sym("()I"));
                match self.find(class, name, kind) {
                    Some((class, method)) => Ok(self.invoke(class, method, &[value])?.int()),
                    None => Ok(id as i32),
                }
            }
            _ => Ok(id as i32),
        }
    }

    fn describe(&mut self, value: Value) -> Result<String, Fault> {
        let id = match value {
            Value::Int(value) => return Ok(value.to_string()),
            Value::Long(value) => return Ok(value.to_string()),
            Value::Float(value) => return Ok(format!("{value:?}")),
            Value::Double(value) => return Ok(format!("{value:?}")),
            Value::Ref(0) => return Ok("null".to_string()),
            Value::Ref(id) => id,
        };
        match &self.heap[id as usize] {
            Object::Text(text) => Ok(text.to_string()),
            Object::Boxed(inner) => self.describe(*inner),
            Object::Builder(text) => Ok(text.clone()),
            Object::Instance(class, slots) => {
                let (class, first) = (*class, slots.first().copied());
                let (name, kind) = (self.sym("toString"), self.sym("()Ljava/lang/String;"));
                if let Some((class, method)) = self.find(class, name, kind) {
                    let text = self.invoke(class, method, &[value])?;
                    return Ok(self.text(text).unwrap_or_default().to_string());
                }
                let named = self.class("java/lang/Enum");
                match first {
                    Some(name) if self.is_a(class, named) => self.describe(name),
                    _ => Ok(self.name(self.classes[class].name).to_string()),
                }
            }
            _ => Ok(String::new()),
        }
    }

    pub(crate) fn text(&self, value: Value) -> Option<Arc<str>> {
        match &self.heap[value.id() as usize] {
            Object::Text(text) => Some(text.clone()),
            _ => None,
        }
    }

    fn items(&mut self, value: Value) -> Vec<Value> {
        match &self.heap[value.id() as usize] {
            Object::Array(items) | Object::List(items) => items.clone(),
            Object::Iter(items, at) => items[*at..].to_vec(),
            Object::Set(table) => table.0.iter().map(|(_, key, _)| *key).collect(),
            Object::Map(table) => {
                let entries = table.0.clone();
                let entries = entries.into_iter();
                entries
                    .map(|(_, key, value)| Value::Ref(self.put(Object::Pair(key, value))))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn seek(&mut self, table: Id, key: Value) -> Result<(i32, Option<usize>), Fault> {
        let hash = self.hash(key)?;
        let (Object::Map(found) | Object::Set(found)) = &self.heap[table as usize] else {
            return Ok((hash, None));
        };
        let same = found.0.iter().enumerate();
        let same = same.filter(|(_, entry)| entry.0 == hash);
        let same: Vec<_> = same.map(|(at, entry)| (at, entry.1)).collect();
        for (at, other) in same {
            if self.equal(key, other)? {
                return Ok((hash, Some(at)));
            }
        }
        Ok((hash, None))
    }

    fn table(&mut self, id: Id) -> Option<&mut Table> {
        match &mut self.heap[id as usize] {
            Object::Map(table) | Object::Set(table) => Some(table),
            _ => None,
        }
    }

    fn insert(&mut self, id: Id, key: Value, value: Value) -> Outcome {
        let (hash, at) = self.seek(id, key)?;
        let Some(table) = self.table(id) else {
            return Ok(Value::NULL);
        };
        match at {
            Some(at) => Ok(std::mem::replace(&mut table.0[at].2, value)),
            None => {
                table.0.push((hash, key, value));
                Ok(Value::NULL)
            }
        }
    }

    fn lookup(&mut self, id: Id, key: Value) -> Result<Option<Value>, Fault> {
        let (_, at) = self.seek(id, key)?;
        Ok(at.and_then(|at| self.table(id).map(|table| table.0[at].2)))
    }

    fn new_set(&mut self, items: Vec<Value>) -> Outcome {
        let set = self.put(Object::Set(Table::default()));
        for item in items {
            self.insert(set, item, item)?;
        }
        Ok(Value::Ref(set))
    }
}
