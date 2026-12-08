use super::super::easing::Easing;
use super::super::providers::{ProviderFrame, Providers};
use super::{
    aggregate, mod_dynamic, quat_euler, src_dynamic, Modifier, Op, Point, PointType, Seg, Src,
};
use glam::Quat;
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::borrow::Cow;
use std::fmt;

/// Convert.ToSingle of a list element (strings are flags or providers)
pub(super) fn num(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => n.as_f64().map(|x| x as f32),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
}

/// ValuesExtensions.DeserializeValues: numbers in runs, each provider string its own entry.
pub(super) fn deserialize_values(items: &[&Value], providers: &mut Providers) -> Option<Vec<Seg>> {
    let mut out = Vec::new();
    let mut run: Vec<f32> = Vec::new();
    for v in items {
        match v {
            Value::String(s) => {
                if !run.is_empty() {
                    out.push(Seg::Static(std::mem::take(&mut run)));
                }
                let k = providers.register(s)?;
                let len = providers.keys[k as usize].len() as u32;
                out.push(Seg::Provider(k, len));
            }
            other => run.push(num(other)?),
        }
    }
    if !run.is_empty() {
        out.push(Seg::Static(run));
    }
    Some(out)
}

pub(super) fn seg_len(s: &Seg) -> usize {
    match s {
        Seg::Static(v) => v.len(),
        Seg::Provider(_, n) => *n as usize,
    }
}

pub(super) enum Elem<'a> {
    Num(f64),
    Bool(bool),
    Str(Cow<'a, str>),
    List(Value),
    Null,
    Other,
}

impl Elem<'_> {
    pub(super) fn num(&self) -> Option<f32> {
        match self {
            Elem::Num(x) => Some(*x as f32),
            Elem::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Elem::Null => Some(0.0),
            _ => None,
        }
    }

    pub(super) fn into_value(self) -> Value {
        match self {
            Elem::Num(x) => Value::from(x),
            Elem::Bool(b) => Value::Bool(b),
            Elem::Str(s) => Value::String(s.into_owned()),
            Elem::List(v) => v,
            Elem::Null => Value::Null,
            Elem::Other => Value::Object(Default::default()),
        }
    }
}

pub(super) struct Push<'s, 'a>(pub(super) &'s mut Vec<Elem<'a>>);

impl<'de> DeserializeSeed<'de> for Push<'_, 'de> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Push<'_, 'de> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any value")
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<(), E> {
        self.0.push(Elem::Bool(v));
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<(), E> {
        self.0.push(Elem::Num(v as f64));
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<(), E> {
        self.0.push(Elem::Num(v as f64));
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<(), E> {
        self.0.push(Elem::Num(v));
        Ok(())
    }
    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<(), E> {
        self.0.push(Elem::Str(Cow::Borrowed(v)));
        Ok(())
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<(), E> {
        self.0.push(Elem::Str(Cow::Owned(v.to_owned())));
        Ok(())
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        self.0.push(Elem::Null);
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut list = Vec::new();
        while let Some(v) = seq.next_element::<Value>()? {
            list.push(v);
        }
        self.0.push(Elem::List(Value::Array(list)));
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        self.0.push(Elem::Other);
        Ok(())
    }
}

pub(super) struct Outer<'s, 'a> {
    pub(super) point: &'s mut Vec<Elem<'a>>,
    pub(super) flat: &'s mut Vec<Elem<'a>>,
}

impl<'de> DeserializeSeed<'de> for Outer<'_, 'de> {
    type Value = bool;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<bool, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Outer<'_, 'de> {
    type Value = bool;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any value")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<bool, A::Error> {
        self.point.clear();
        while seq.next_element_seed(Push(&mut *self.point))?.is_some() {}
        Ok(true)
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<bool, E> {
        Push(self.flat).visit_bool(v).map(|_| false)
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<bool, E> {
        Push(self.flat).visit_u64(v).map(|_| false)
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<bool, E> {
        Push(self.flat).visit_i64(v).map(|_| false)
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<bool, E> {
        Push(self.flat).visit_f64(v).map(|_| false)
    }
    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<bool, E> {
        Push(self.flat).visit_borrowed_str(v).map(|_| false)
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<bool, E> {
        Push(self.flat).visit_str(v).map(|_| false)
    }
    fn visit_unit<E: de::Error>(self) -> Result<bool, E> {
        Push(self.flat).visit_unit().map(|_| false)
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<bool, A::Error> {
        Push(self.flat).visit_map(map).map(|_| false)
    }
}

#[derive(Default)]
pub(super) struct ReadPoints {
    pub(super) points: Vec<Point>,
    pub(super) general: Vec<(usize, Vec<Value>)>,
    pub(super) throws: Option<usize>,
}

impl ReadPoints {
    pub(super) fn add(&mut self, list: &mut Vec<Elem>, ty: PointType) {
        match static_point(list, ty) {
            Some(Some(p)) => self.points.push(p),
            r => {
                if r.is_none() {
                    self.throws.get_or_insert(self.points.len());
                } else {
                    self.general.push((
                        self.points.len(),
                        list.drain(..).map(Elem::into_value).collect(),
                    ));
                }
                self.points.push(Point {
                    time: 0.0,
                    easing: Easing::Linear,
                    smooth: false,
                    hsv: false,
                    src: Src::Static([0.0; 4]),
                    mods: Vec::new(),
                    folded: None,
                });
            }
        }
    }
}

pub(super) struct DefVisitor<'s, 'a> {
    pub(super) ty: PointType,
    pub(super) point: &'s mut Vec<Elem<'a>>,
    pub(super) flat: &'s mut Vec<Elem<'a>>,
}

impl<'de> Visitor<'de> for DefVisitor<'_, 'de> {
    type Value = Option<ReadPoints>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a point list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let DefVisitor { ty, point, flat } = self;
        let mut out = ReadPoints::default();
        if seq.next_element_seed(Outer {
            point: &mut *point,
            flat: &mut *flat,
        })? == Some(true)
        {
            out.add(point, ty);
            let mut lists = true;
            while let Some(is_point) = seq.next_element_seed(Outer {
                point: &mut *point,
                flat: &mut *flat,
            })? {
                if !is_point {
                    lists = false;
                } else if lists {
                    out.add(point, ty);
                }
            }
            return Ok(lists.then_some(out));
        }
        while seq.next_element_seed(Push(&mut *flat))?.is_some() {}
        flat.push(Elem::Num(0.0));
        out.add(flat, ty);
        Ok(Some(out))
    }
}

pub(super) fn static_point(list: &[Elem], ty: PointType) -> Option<Option<Point>> {
    let size = ty.size();
    let mut v = [0.0f32; 5];
    let mut n = 0;
    let (mut easing, mut smooth, mut hsv) = (None::<&str>, false, false);
    for x in list {
        match x {
            Elem::Str(s) if !s.starts_with("base") => {
                if easing.is_none() && s.starts_with("ease") {
                    easing = Some(s.as_ref());
                }
                smooth |= s == "splineCatmullRom";
                hsv |= s == "lerpHSV";
            }
            Elem::Num(_) | Elem::Bool(_) | Elem::Null if n <= size => {
                v[n] = x.num()?;
                n += 1;
            }
            _ => return Some(None),
        }
    }
    if n != size + 1 {
        return Some(None);
    }
    let easing = match easing {
        Some(e) => Easing::parse(e)?,
        None => Easing::Linear,
    };
    let mut a = [0.0; 4];
    a[..size].copy_from_slice(&v[..size]);
    let src = Src::Static(a);
    let folded = Some((
        a,
        if ty == PointType::Quat {
            quat_euler(a)
        } else {
            Quat::IDENTITY
        },
    ));
    Some(Some(Point {
        time: v[size],
        easing,
        smooth: ty == PointType::Vec3 && smooth,
        hsv: ty == PointType::Vec4 && hsv,
        src,
        mods: Vec::new(),
        folded,
    }))
}

pub(super) fn group<'a>(
    list: &'a [Value],
) -> Option<(Vec<&'a Value>, Vec<&'a str>, Vec<&'a [Value]>)> {
    let mut values = Vec::new();
    let mut flags = Vec::new();
    let mut mods = Vec::new();
    for v in list {
        match v {
            Value::String(s) if !s.starts_with("base") => flags.push(s.as_str()),
            Value::Array(a) => mods.push(a.as_slice()),
            Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => values.push(v),
            _ => return None,
        }
    }
    Some((values, flags, mods))
}

pub(super) fn parse_modifier(
    list: &[Value],
    ty: PointType,
    providers: &mut Providers,
) -> Option<Modifier> {
    let (values, flags, mods) = group(list)?;
    if flags.len() != 1 {
        return None;
    }
    let op = match flags[0] {
        "opAdd" => Op::Add,
        "opSub" => Op::Sub,
        "opMul" => Op::Mul,
        "opDiv" => Op::Div,
        _ => return None,
    };
    let segs = deserialize_values(&values, providers)?;
    if segs.is_empty() {
        return None;
    }
    let size = ty.size();
    let src = match segs.as_slice() {
        [Seg::Static(v)] if v.len() == size => {
            let mut a = [0.0; 4];
            a[..size].copy_from_slice(v);
            Src::Static(a)
        }
        _ => {
            if segs.iter().map(seg_len).sum::<usize>() != size {
                return None;
            }
            Src::Values(segs)
        }
    };
    let mods = mods
        .into_iter()
        .map(|m| parse_modifier(m, ty, providers))
        .collect::<Option<Vec<_>>>()?;
    Some(Modifier { op, src, mods })
}

pub(super) fn general_point(
    rp: &[Value],
    ty: PointType,
    providers: &mut Providers,
) -> Option<(Point, bool)> {
    let size = ty.size();
    let (values, flags, mods) = group(rp)?;
    let mut easing = Easing::Linear;
    if let Some(e) = flags.iter().find(|f| f.starts_with("ease")) {
        easing = Easing::parse(e)?;
    }
    let smooth = ty == PointType::Vec3 && flags.contains(&"splineCatmullRom");
    let hsv = ty == PointType::Vec4 && flags.contains(&"lerpHSV");
    let segs = deserialize_values(&values, providers)?;
    if segs.is_empty() {
        return None;
    }
    let (src, time) = match segs.as_slice() {
        [Seg::Static(v)] if v.len() == size + 1 => {
            let mut a = [0.0; 4];
            a[..size].copy_from_slice(&v[..size]);
            (Src::Static(a), v[size])
        }
        _ => {
            if segs.iter().map(seg_len).sum::<usize>() != size + 1 {
                return None;
            }
            let time = match segs.last() {
                Some(Seg::Static(v)) => *v.last().unwrap_or(&0.0),
                _ => 0.0,
            };
            (Src::Values(segs), time)
        }
    };
    let mods = mods
        .into_iter()
        .map(|m| parse_modifier(m, ty, providers))
        .collect::<Option<Vec<_>>>()?;
    let dyn_point = src_dynamic(&src) || mods.iter().any(mod_dynamic);
    let folded = if dyn_point {
        None
    } else {
        let pf = ProviderFrame::default();
        let v = aggregate(&src, &mods, ty, &pf);
        Some((
            v,
            if ty == PointType::Quat {
                quat_euler(v)
            } else {
                Quat::IDENTITY
            },
        ))
    };
    Some((
        Point {
            time,
            easing,
            smooth,
            hsv,
            src,
            mods,
            folded,
        },
        dyn_point,
    ))
}
