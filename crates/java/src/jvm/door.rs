use super::*;

type Found = (ClassId, Sym, Sym);

#[derive(Default)]
pub(super) struct Doors {
    methods: FxHashMap<(usize, usize), Option<Found>>,
    slots: FxHashMap<usize, Option<usize>>,
}

impl Vm {
    pub(crate) fn refuel(&mut self, fuel: u64) {
        self.fuel = fuel;
        self.depth = 0;
    }

    pub(crate) fn home(&mut self, short: &str) -> Option<ClassId> {
        let real = self.names.class(short)?;
        let class = self.class(&real);
        self.classes[class].known.then_some(class)
    }

    pub(crate) fn hook(&mut self, key: &str, label: &'static str, hook: Hook) {
        let (short, _) = key.split_once('.').unwrap_or((key, ""));
        let Some(class) = self.home(short) else {
            return;
        };
        let known = self.names.member(key);
        let known: Vec<_> = known
            .iter()
            .map(|(name, kind)| (self.sym(name), (!kind.is_empty()).then(|| self.sym(kind))))
            .collect();
        let methods = self.classes[class].methods.iter_mut();
        let mut methods: Vec<_> = methods
            .filter(|method| {
                let mut known = known.iter();
                known.any(|(name, kind)| {
                    method.name == *name && kind.is_none_or(|kind| kind == method.kind)
                })
            })
            .collect();
        let bare = methods.iter().any(|method| method.code.is_none());
        for method in &mut methods {
            if !bare || method.code.is_none() {
                method.hook = Some((label, hook));
            }
        }
    }

    pub(crate) fn original(&mut self, call: Call, args: &[Value]) -> Outcome {
        self.steps(call.class, call.method, args)
    }

    pub(crate) fn freeze(&mut self, short: &str, label: &'static str) {
        let Some(class) = self.home(short) else {
            return;
        };
        self.classes[class].ready = true;
        for at in 0..self.classes[class].statics.len() {
            let slot = &self.classes[class].statics[at];
            let (name, kind) = (self.name(slot.name), self.name(slot.kind));
            if kind.starts_with('L')
                && let Some(clear) = self.names.clear(short, &name)
            {
                let text = self.put(Object::Text(clear.to_lowercase().into()));
                let tag = self.put(Object::Tag(label, vec![Value::Ref(text)]));
                self.classes[class].statics[at].value = Value::Ref(tag);
            }
        }
    }

    fn door(&mut self, key: &'static str, count: usize) -> Option<Found> {
        let at = (key.as_ptr() as usize, count);
        if let Some(found) = self.doors.methods.get(&at) {
            return *found;
        }
        let (short, _) = key.split_once('.')?;
        let mut found = None;
        if let Some(class) = self.home(short) {
            for (name, kind) in self.names.member(key) {
                let name = self.sym(&name);
                let wanted = (!kind.is_empty()).then(|| self.sym(&kind));
                for method in 0..self.classes[class].methods.len() {
                    let method = &self.classes[class].methods[method];
                    let kind = method.kind;
                    if found.is_none()
                        && method.name == name
                        && wanted.is_none_or(|wanted| wanted == kind)
                        && self.shape(kind).params.len() == count
                    {
                        found = Some((class, name, kind));
                    }
                }
            }
        }
        self.doors.methods.insert(at, found);
        found
    }

    pub(crate) fn knows(&mut self, key: &'static str, count: usize) -> bool {
        self.door(key, count).is_some()
    }

    pub(crate) fn ask(&mut self, object: Value, key: &'static str, args: &[Value]) -> Outcome {
        let (_, name, kind) = self.door(key, args.len()).ok_or(Fault::Thrown)?;
        let mut all = vec![object];
        all.extend_from_slice(args);
        self.send(name, kind, &all)
    }

    pub(crate) fn run_static(&mut self, key: &'static str, args: &[Value]) -> Outcome {
        let (class, name, kind) = self.door(key, args.len()).ok_or(Fault::Thrown)?;
        self.prepare(class);
        self.call(class, name, kind, args)
    }

    pub(crate) fn make(&mut self, short: &str) -> Value {
        match self.home(short) {
            Some(class) => Value::Ref(self.create(class)),
            None => Value::NULL,
        }
    }

    pub(crate) fn build(&mut self, key: &'static str, args: &[Value]) -> Value {
        let (short, _) = key.split_once('.').unwrap_or((key, ""));
        let object = self.make(short);
        if let Some((class, name, kind)) = self.door(key, args.len()) {
            let mut all = vec![object];
            all.extend_from_slice(args);
            let _ = self.call(class, name, kind, &all);
        }
        object
    }

    pub(crate) fn belongs(&mut self, object: Value, key: &str) -> bool {
        let owner = self.home(key.split_once('.').map_or(key, |(short, _)| short));
        match (self.class_of(object), owner) {
            (Some(class), Some(owner)) => self.is_a(class, owner),
            _ => false,
        }
    }

    pub(crate) fn wake(&mut self, short: &str) -> Option<ClassId> {
        let class = self.home(short)?;
        self.prepare(class);
        Some(class)
    }

    fn slot(&mut self, key: &'static str) -> Option<usize> {
        let at = key.as_ptr() as usize;
        if let Some(slot) = self.doors.slots.get(&at) {
            return *slot;
        }
        let (short, _) = key.split_once('.')?;
        let mut slot = None;
        if let (Some(class), Some((name, _))) = (self.home(short), self.names.member(key).first()) {
            let name = self.sym(name);
            slot = self.classes[class]
                .slots
                .iter()
                .rposition(|slot| slot.name == name);
        }
        self.doors.slots.insert(at, slot);
        slot
    }

    pub(crate) fn holds(&mut self, key: &'static str) -> bool {
        self.slot(key).is_some()
    }

    pub(crate) fn fetch(&mut self, object: Value, key: &'static str) -> Value {
        if !self.belongs(object, key) {
            return Value::NULL;
        }
        let slot = self.slot(key);
        match (&self.heap[object.id() as usize], slot) {
            (Object::Instance(_, slots), Some(slot)) => {
                slots.get(slot).copied().unwrap_or(Value::NULL)
            }
            _ => Value::NULL,
        }
    }

    pub(crate) fn store(&mut self, object: Value, key: &'static str, value: Value) {
        if !self.belongs(object, key) {
            return;
        }
        let slot = self.slot(key);
        if let (Object::Instance(_, slots), Some(slot)) =
            (&mut self.heap[object.id() as usize], slot)
            && let Some(place) = slots.get_mut(slot)
        {
            *place = value;
        }
    }

    pub(crate) fn fixed(&mut self, key: &'static str) -> Value {
        let Some((short, _)) = key.split_once('.') else {
            return Value::NULL;
        };
        let (Some(class), Some((name, _))) =
            (self.home(short), self.names.member(key).first().cloned())
        else {
            return Value::NULL;
        };
        self.prepare(class);
        let name = self.sym(&name);
        let mut statics = self.classes[class].statics.iter();
        statics
            .find(|slot| slot.name == name)
            .map_or(Value::NULL, |slot| slot.value)
    }

    pub(crate) fn members(&mut self, short: &str) -> Vec<Value> {
        let Some(class) = self.home(short) else {
            return Vec::new();
        };
        let array = self.constants_of(class).unwrap_or(Value::NULL);
        self.items(array)
    }

    pub(crate) fn member(&mut self, short: &str, name: &str) -> Value {
        let members = self.members(short);
        let named = members.into_iter().find(|member| {
            self.describe_name(*member)
                .is_some_and(|label| label.eq_ignore_ascii_case(name))
        });
        named.unwrap_or(Value::NULL)
    }

    pub(crate) fn quote(&mut self, text: &str) -> Value {
        Value::Ref(self.literal(text))
    }

    pub(crate) fn series(&mut self, items: Vec<Value>) -> Value {
        Value::Ref(self.put(Object::List(items)))
    }

    pub(crate) fn vector(&mut self, parts: [f32; 3]) -> Value {
        Value::Ref(self.put(Object::Vector(parts)))
    }

    pub(crate) fn boxed(&mut self, value: Value) -> Value {
        self.fit(value, b'L')
    }

    pub(crate) fn is_lambda(&self, value: Value) -> bool {
        matches!(self.heap[value.id() as usize], Object::Lambda(_))
    }

    pub(crate) fn opened(&self, value: Value) -> Value {
        match &self.heap[value.id() as usize] {
            Object::Boxed(inner) => *inner,
            _ => value,
        }
    }

    pub(crate) fn cell(&mut self, value: Value) -> Value {
        Value::Ref(self.put(Object::Cell(value)))
    }

    pub(crate) fn name_of(&self, member: Value) -> Arc<str> {
        self.describe_name(member).unwrap_or_default()
    }

    pub(crate) fn tag(&mut self, label: &'static str, args: &[Value]) -> Value {
        Value::Ref(self.put(Object::Tag(label, args.to_vec())))
    }

    pub(crate) fn tagged(&self, value: Value) -> Option<(&'static str, &[Value])> {
        match &self.heap[value.id() as usize] {
            Object::Tag(label, args) => Some((label, args)),
            _ => None,
        }
    }

    pub(crate) fn matrix(&self, value: Value) -> Option<space::Grid> {
        match &self.heap[value.id() as usize] {
            Object::Matrix(grid) => Some(**grid),
            Object::Instance(_, rows) if rows.len() == 16 => {
                Some(std::array::from_fn(|at| rows[at % 4 * 4 + at / 4].float()))
            }
            _ => None,
        }
    }

    pub(crate) fn class_of(&self, value: Value) -> Option<ClassId> {
        match &self.heap[value.id() as usize] {
            Object::Instance(class, _) | Object::Plain(class) => Some(*class),
            _ => None,
        }
    }

    pub(crate) fn fields(&self, object: Value) -> Vec<(u8, Value)> {
        match &self.heap[object.id() as usize] {
            Object::Instance(class, slots) => {
                let kinds = self.classes[*class].slots.iter();
                let kinds = kinds.map(|slot| self.names_of(slot.kind));
                kinds.zip(slots.iter().copied()).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn slots(&mut self, object: Value) -> Option<&mut Vec<Value>> {
        match &mut self.heap[object.id() as usize] {
            Object::Instance(_, slots) => Some(slots),
            _ => None,
        }
    }

    fn names_of(&self, kind: Sym) -> u8 {
        self.syms_text[kind as usize]
            .as_bytes()
            .first()
            .copied()
            .unwrap_or(b'L')
    }

    pub(crate) fn entries(&self, map: Value) -> Vec<(Value, Value)> {
        match &self.heap[map.id() as usize] {
            Object::Map(table) => table
                .0
                .iter()
                .map(|(_, key, value)| (*key, *value))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn pair(&self, pair: Value) -> Option<(Value, Value)> {
        match self.heap[pair.id() as usize] {
            Object::Pair(first, second) => Some((first, second)),
            _ => None,
        }
    }

    pub(crate) fn list(&self, list: Value) -> &[Value] {
        match &self.heap[list.id() as usize] {
            Object::Array(items) | Object::List(items) => items,
            _ => &[],
        }
    }

    pub(crate) fn label(&mut self, value: Value) -> String {
        self.describe(value).unwrap_or_default()
    }
}
