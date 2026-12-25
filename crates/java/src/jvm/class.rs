use std::sync::Arc;

pub(super) const STATIC: u16 = 0x0008;

#[derive(Debug, Clone)]
pub(super) enum Constant {
    Gap,
    Text(Arc<str>),
    Int(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class(u16),
    Literal(u16),
    Member { owner: u16, about: u16 },
    About { name: u16, kind: u16 },
    Handle { mode: u8, member: u16 },
    Shape,
    Dynamic { bootstrap: u16, about: u16 },
}

#[derive(Debug, Clone)]
pub(super) struct Code {
    pub room: usize,
    pub bytes: Arc<[u8]>,
}

#[derive(Debug)]
pub(super) struct Member {
    pub access: u16,
    pub name: Arc<str>,
    pub kind: Arc<str>,
    pub code: Option<Code>,
    pub value: Option<u16>,
}

#[derive(Debug, Clone)]
pub(super) struct Bootstrap {
    pub handle: u16,
    pub args: Vec<u16>,
}

#[derive(Debug)]
pub(super) struct ClassFile {
    pub parent: Option<Arc<str>>,
    pub interfaces: Vec<Arc<str>>,
    pub constants: Vec<Constant>,
    pub fields: Vec<Member>,
    pub methods: Vec<Member>,
    pub bootstraps: Vec<Bootstrap>,
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(count)?;
        self.0 = tail;
        Some(head)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn short(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn int(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }

    fn shorts(&mut self) -> Option<Vec<u16>> {
        let count = self.short()?;
        (0..count).map(|_| self.short()).collect()
    }

    fn constant(&mut self) -> Option<Constant> {
        Some(match self.byte()? {
            1 => {
                let size = self.short()?;
                Constant::Text(String::from_utf8_lossy(self.take(size.into())?).into())
            }
            3 => Constant::Int(self.int()? as i32),
            4 => Constant::Float(f32::from_bits(self.int()?)),
            5 => Constant::Long(self.long()? as i64),
            6 => Constant::Double(f64::from_bits(self.long()?)),
            7 => Constant::Class(self.short()?),
            8 => Constant::Literal(self.short()?),
            9..=11 => Constant::Member {
                owner: self.short()?,
                about: self.short()?,
            },
            12 => Constant::About {
                name: self.short()?,
                kind: self.short()?,
            },
            15 => Constant::Handle {
                mode: self.byte()?,
                member: self.short()?,
            },
            16 => {
                self.short()?;
                Constant::Shape
            }
            17 | 18 => Constant::Dynamic {
                bootstrap: self.short()?,
                about: self.short()?,
            },
            19 | 20 => {
                self.short()?;
                Constant::Gap
            }
            _ => return None,
        })
    }

    fn attributes(
        &mut self,
        constants: &[Constant],
        mut found: impl FnMut(&str, Bytes<'a>) -> Option<()>,
    ) -> Option<()> {
        for _ in 0..self.short()? {
            let name = text(constants, self.short()?)?;
            let size = self.int()? as usize;
            found(&name, Bytes(self.take(size)?))?;
        }
        Some(())
    }

    fn members(&mut self, constants: &[Constant]) -> Option<Vec<Member>> {
        let count = self.short()?;
        let mut members = Vec::with_capacity(count.into());
        for _ in 0..count {
            let mut member = Member {
                access: self.short()?,
                name: text(constants, self.short()?)?,
                kind: text(constants, self.short()?)?,
                code: None,
                value: None,
            };
            self.attributes(constants, |name, mut body| {
                match name {
                    "Code" => {
                        body.short()?;
                        let room = body.short()?.into();
                        let size = body.int()? as usize;
                        let bytes = body.take(size)?.into();
                        member.code = Some(Code { room, bytes });
                    }
                    "ConstantValue" => member.value = body.short(),
                    _ => {}
                }
                Some(())
            })?;
            members.push(member);
        }
        Some(members)
    }
}

pub(super) fn text(constants: &[Constant], index: u16) -> Option<Arc<str>> {
    match constants.get(usize::from(index))? {
        Constant::Text(text) => Some(text.clone()),
        Constant::Class(at) | Constant::Literal(at) => match constants.get(usize::from(*at))? {
            Constant::Text(text) => Some(text.clone()),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn about(constants: &[Constant], index: u16) -> Option<(Arc<str>, Arc<str>)> {
    match constants.get(usize::from(index))? {
        Constant::About { name, kind } => Some((text(constants, *name)?, text(constants, *kind)?)),
        _ => None,
    }
}

impl ClassFile {
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(bytes);
        if bytes.int()? != 0xCAFE_BABE {
            return None;
        }
        bytes.int()?;
        let count = usize::from(bytes.short()?);
        let mut constants = Vec::with_capacity(count);
        constants.push(Constant::Gap);
        while constants.len() < count {
            let constant = bytes.constant()?;
            let wide = matches!(constant, Constant::Long(_) | Constant::Double(_));
            constants.push(constant);
            if wide {
                constants.push(Constant::Gap);
            }
        }
        bytes.int()?;
        let parent = text(&constants, bytes.short()?);
        let interfaces = bytes.shorts()?;
        let interfaces = interfaces.iter().map(|index| text(&constants, *index));
        let interfaces = interfaces.collect::<Option<_>>()?;
        let fields = bytes.members(&constants)?;
        let methods = bytes.members(&constants)?;
        let mut bootstraps = Vec::new();
        bytes.attributes(&constants, |name, mut body| {
            if name == "BootstrapMethods" {
                for _ in 0..body.short()? {
                    bootstraps.push(Bootstrap {
                        handle: body.short()?,
                        args: body.shorts()?,
                    });
                }
            }
            Some(())
        })?;
        Some(Self {
            parent,
            interfaces,
            constants,
            fields,
            methods,
            bootstraps,
        })
    }
}
