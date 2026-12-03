//! Heck point definitions (PointDefinition<T>): keyframes with per-point easings, `splineCatmullRom`, `lerpHSV`,
//! modifiers (`[values..., "opAdd", [nested]...]`) and base-provider values (`"baseHeadPosition.xz"`).
//!
//! Parsing follows PointDefinition<T>'s constructor: a flat list is one point at time 0; a point's elements are
//! grouped (first-appearance order) into values (numbers and "base..." strings), flags (other strings) and modifiers
//! (lists). Anything the mod throws on gives None. Only points with modifiers or providers (rare) build a
//! serde_json::Value for the general path.

use std::borrow::Cow;
use std::fmt;

use glam::{Quat, Vec3, Vec4};
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use super::easing::Easing;
use super::providers::{ProviderFrame, Providers};
use crate::umath::{euler_deg, lerp_unclamped};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointType {
    Float,
    Vec3,
    Vec4,
    /// Unity euler angles in degrees, interpolated as quaternions.
    Quat,
}

impl PointType {
    /// ARRAY_SIZE.
    pub fn size(self) -> usize {
        match self {
            PointType::Float => 1,
            PointType::Vec3 | PointType::Quat => 3,
            PointType::Vec4 => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PValue {
    F(f32),
    V3(Vec3),
    V4(Vec4),
    Q(Quat),
}

impl PValue {
    pub fn f(self) -> f32 {
        match self {
            PValue::F(x) => x,
            _ => 0.0,
        }
    }
    pub fn v3(self) -> Vec3 {
        match self {
            PValue::V3(v) => v,
            PValue::V4(v) => v.truncate(),
            _ => Vec3::ZERO,
        }
    }
    pub fn v4(self) -> Vec4 {
        match self {
            PValue::V4(v) => v,
            PValue::V3(v) => v.extend(0.0),
            _ => Vec4::ZERO,
        }
    }
    pub fn q(self) -> Quat {
        match self {
            PValue::Q(q) => q,
            _ => Quat::IDENTITY,
        }
    }
}

/// Heck.Animation.Operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

/// One IValues of a point or modifier.
#[derive(Clone, Debug, PartialEq)]
enum Seg {
    Static(Vec<f32>),
    /// A provider key index and its float count.
    Provider(u32, u32),
}

#[derive(Clone, Debug, PartialEq)]
enum Src {
    /// StaticValues of exactly the needed size.
    Static([f32; 4]),
    Values(Vec<Seg>),
}

#[derive(Clone, Debug, PartialEq)]
struct Modifier {
    op: Op,
    src: Src,
    mods: Vec<Modifier>,
}

#[derive(Clone, Debug, PartialEq)]
struct Point {
    time: f32,
    easing: Easing,
    smooth: bool,
    hsv: bool,
    src: Src,
    mods: Vec<Modifier>,
    /// The value of a point without providers: raw floats, and the quaternion.
    folded: Option<([f32; 4], Quat)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointDef {
    pub ty: PointType,
    points: Vec<Point>,
    /// HasBaseProvider.
    pub dynamic: bool,
}

/// Convert.ToSingle of a list element (strings are flags or providers here). CustomJSONData keeps a JSON null in the
/// list and Convert.ToSingle(null) is 0.
fn num(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => n.as_f64().map(|x| x as f32),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
}

/// ValuesExtensions.DeserializeValues: numbers in runs, each provider string its own entry.
fn deserialize_values(items: &[&Value], providers: &mut Providers) -> Option<Vec<Seg>> {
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

fn seg_len(s: &Seg) -> usize {
    match s {
        Seg::Static(v) => v.len(),
        Seg::Provider(_, n) => *n as usize,
    }
}

/// One element of a point list as read from the JSON text.
enum Elem<'a> {
    Num(f64),
    Bool(bool),
    Str(Cow<'a, str>),
    /// A modifier, for the general path.
    List(Value),
    Null,
    /// An object: the constructor throws on it.
    Other,
}

impl Elem<'_> {
    /// [`num`] of the element.
    fn num(&self) -> Option<f32> {
        match self {
            Elem::Num(x) => Some(*x as f32),
            Elem::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Elem::Null => Some(0.0),
            _ => None,
        }
    }

    fn into_value(self) -> Value {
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

/// Reads one element into the list (a seed that pushes: faster than returning the element).
struct Push<'s, 'a>(&'s mut Vec<Elem<'a>>);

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

/// An element of the definition list: a point (its elements into `point`; true) or a value (into `flat`; false).
struct Outer<'s, 'a> {
    point: &'s mut Vec<Elem<'a>>,
    flat: &'s mut Vec<Elem<'a>>,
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

/// A definition's points as read, before the providers see any: the common points folded, a placeholder for each of
/// the others (`general`: index and elements) and the first point that throws.
#[derive(Default)]
struct ReadPoints {
    points: Vec<Point>,
    general: Vec<(usize, Vec<Value>)>,
    throws: Option<usize>,
}

impl ReadPoints {
    fn add(&mut self, list: &mut Vec<Elem>, ty: PointType) {
        match static_point(list, ty) {
            Some(Some(p)) => self.points.push(p),
            r => {
                if r.is_none() {
                    self.throws.get_or_insert(self.points.len());
                } else {
                    self.general.push((self.points.len(), list.drain(..).map(Elem::into_value).collect()));
                }
                self.points.push(Point { time: 0.0, easing: Easing::Linear, smooth: false, hsv: false, src: Src::Static([0.0; 4]), mods: Vec::new(), folded: None });
            }
        }
    }
}

/// A definition's points; None when a list of points holds something else than a list.
struct DefVisitor<'s, 'a> {
    ty: PointType,
    point: &'s mut Vec<Elem<'a>>,
    flat: &'s mut Vec<Elem<'a>>,
}

impl<'de> Visitor<'de> for DefVisitor<'_, 'de> {
    type Value = Option<ReadPoints>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a point list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let DefVisitor { ty, point, flat } = self;
        let mut out = ReadPoints::default();
        if seq.next_element_seed(Outer { point: &mut *point, flat: &mut *flat })? == Some(true) {
            out.add(point, ty);
            let mut lists = true;
            while let Some(is_point) = seq.next_element_seed(Outer { point: &mut *point, flat: &mut *flat })? {
                if !is_point {
                    lists = false;
                } else if lists {
                    out.add(point, ty);
                }
            }
            return Ok(lists.then_some(out));
        }
        // a flat list is a single point at time 0
        while seq.next_element_seed(Push(&mut *flat))?.is_some() {}
        flat.push(Elem::Num(0.0));
        out.add(flat, ty);
        Ok(Some(out))
    }
}

/// The common point (numbers and flags only) without allocations: the same Point the general path builds. Some(None)
/// for any other shape (the general path decides it), None where the constructor throws.
fn static_point(list: &[Elem], ty: PointType) -> Option<Option<Point>> {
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
    let folded = Some((a, if ty == PointType::Quat { quat_euler(a) } else { Quat::IDENTITY }));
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

/// (values, flags, modifiers) of a raw point / modifier list.
fn group<'a>(list: &'a [Value]) -> Option<(Vec<&'a Value>, Vec<&'a str>, Vec<&'a [Value]>)> {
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

fn parse_modifier(list: &[Value], ty: PointType, providers: &mut Providers) -> Option<Modifier> {
    let (values, flags, mods) = group(list)?;
    if flags.len() != 1 {
        return None;
    }
    let op = match flags[0] {
        "opAdd" => Op::Add,
        "opSub" => Op::Sub,
        "opMul" => Op::Mul,
        "opDiv" => Op::Div,
        // opNone parses but every Aggregate throws on it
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
    let mods = mods.into_iter().map(|m| parse_modifier(m, ty, providers)).collect::<Option<Vec<_>>>()?;
    Some(Modifier { op, src, mods })
}

fn src_dynamic(s: &Src) -> bool {
    matches!(s, Src::Values(segs) if segs.iter().any(|x| matches!(x, Seg::Provider(..))))
}

fn mod_dynamic(m: &Modifier) -> bool {
    src_dynamic(&m.src) || m.mods.iter().any(mod_dynamic)
}

/// Modifier<T>.FillValues: the first `size` floats of the values, in order.
fn fill(src: &Src, size: usize, pf: &ProviderFrame) -> [f32; 4] {
    let segs = match src {
        Src::Static(a) => return *a,
        Src::Values(segs) => segs,
    };
    let mut out = [0.0; 4];
    let mut i = 0;
    let mut put = |x: f32| {
        if i < size {
            out[i] = x;
            i += 1;
        }
    };
    for s in segs {
        match s {
            Seg::Static(v) => v.iter().for_each(|&x| put(x)),
            Seg::Provider(k, n) => {
                let vals = pf.values.get(*k as usize).copied().unwrap_or([0.0; 4]);
                vals.iter().take(*n as usize).for_each(|&x| put(x));
            }
        }
    }
    out
}

/// The raw value of a modifier chain: component-wise ops (quaternions in euler space).
fn aggregate(src: &Src, mods: &[Modifier], ty: PointType, pf: &ProviderFrame) -> [f32; 4] {
    let size = ty.size();
    let mut cur = fill(src, size, pf);
    for m in mods {
        let mv = aggregate(&m.src, &m.mods, ty, pf);
        for i in 0..size {
            cur[i] = match m.op {
                Op::Add => cur[i] + mv[i],
                Op::Sub => cur[i] - mv[i],
                Op::Mul => cur[i] * mv[i],
                // mod bug not ported: Vector4 DivideByComponent returns a Vector3 (w lost)
                Op::Div => cur[i] / mv[i],
            };
        }
    }
    cur
}

#[inline]
pub fn quat_euler(v: [f32; 4]) -> Quat {
    euler_deg(v[0], v[1], v[2])
}

/// One point with modifiers or providers: the point and whether it reads a provider; None where the constructor
/// throws.
fn general_point(rp: &[Value], ty: PointType, providers: &mut Providers) -> Option<(Point, bool)> {
    let size = ty.size();
    let (values, flags, mods) = group(rp)?;
    let mut easing = Easing::Linear;
    // the first "ease*" flag; an unknown name throws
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
            // the last value of the last IValues; a provider there reads its (zero) state at load
            let time = match segs.last() {
                Some(Seg::Static(v)) => *v.last().unwrap_or(&0.0),
                _ => 0.0,
            };
            (Src::Values(segs), time)
        }
    };
    let mods = mods.into_iter().map(|m| parse_modifier(m, ty, providers)).collect::<Option<Vec<_>>>()?;
    let dyn_point = src_dynamic(&src) || mods.iter().any(mod_dynamic);
    let folded = if dyn_point {
        None
    } else {
        let pf = ProviderFrame::default();
        let v = aggregate(&src, &mods, ty, &pf);
        Some((v, if ty == PointType::Quat { quat_euler(v) } else { Quat::IDENTITY }))
    };
    Some((Point { time, easing, smooth, hsv, src, mods, folded }, dyn_point))
}

impl PointDef {
    /// PointDefinition<T>(list), or None where the constructor throws. The general points are parsed in order once the
    /// whole list is known to be well formed, as the constructor sees it.
    pub fn parse(raw: &str, ty: PointType, providers: &mut Providers) -> Option<PointDef> {
        let (mut point, mut flat) = (Vec::new(), Vec::new());
        let mut de = serde_json::Deserializer::from_str(raw);
        let read = de.deserialize_seq(DefVisitor { ty, point: &mut point, flat: &mut flat }).ok()??;
        de.end().ok()?;
        let ReadPoints { mut points, general, throws } = read;
        let mut dynamic = false;
        if !general.is_empty() || throws.is_some() {
            // the points in order: the general ones register their providers until the first throw
            let mut general = general.into_iter().peekable();
            for i in 0..points.len() {
                if throws == Some(i) {
                    return None;
                }
                if let Some((_, list)) = general.next_if(|g| g.0 == i) {
                    let (p, d) = general_point(&list, ty, providers)?;
                    dynamic |= d;
                    points[i] = p;
                }
            }
        }
        Some(PointDef { ty, points, dynamic })
    }

    pub fn count(&self) -> usize {
        self.points.len()
    }

    /// Static points only (providers vary).
    pub fn points_equal(&self, a: usize, b: usize) -> bool {
        match (&self.points[a].folded, &self.points[b].folded) {
            (Some((x, _)), Some((y, _))) => (0..self.ty.size()).all(|i| (x[i] - y[i]).abs() < 1e-6),
            _ => false,
        }
    }

    pub fn point_time(&self, i: usize) -> f32 {
        self.points[i].time
    }

    pub fn point_easing(&self, i: usize) -> Easing {
        self.points[i].easing
    }

    pub fn point_smooth(&self, i: usize) -> bool {
        self.points[i].smooth
    }

    /// SearchIndex: the largest l with points[l].time < t.
    pub fn search(&self, t: f32) -> usize {
        let (mut l, mut r) = (0usize, self.points.len());
        while l + 1 < r {
            let m = (l + r) / 2;
            if self.points[m].time < t {
                l = m;
            } else {
                r = m;
            }
        }
        l
    }

    /// Raw floats (euler for quaternions) and the quaternion.
    fn point_value(&self, i: usize, pf: &ProviderFrame) -> ([f32; 4], Quat) {
        let p = &self.points[i];
        if let Some(f) = p.folded {
            return f;
        }
        let v = aggregate(&p.src, &p.mods, self.ty, pf);
        (v, if self.ty == PointType::Quat { quat_euler(v) } else { Quat::IDENTITY })
    }

    fn typed(&self, v: ([f32; 4], Quat)) -> PValue {
        match self.ty {
            PointType::Float => PValue::F(v.0[0]),
            PointType::Vec3 => PValue::V3(Vec3::new(v.0[0], v.0[1], v.0[2])),
            PointType::Vec4 => PValue::V4(Vec4::from_array(v.0)),
            PointType::Quat => PValue::Q(v.1),
        }
    }

    /// PointDefinition<T>.Interpolate(time, out last).
    pub fn interpolate(&self, t: f32, pf: &ProviderFrame) -> (PValue, bool) {
        let n = self.points.len();
        if n == 0 {
            return (self.typed(([0.0; 4], Quat::IDENTITY)), false);
        }
        if self.points[n - 1].time <= t {
            return (self.typed(self.point_value(n - 1, pf)), true);
        }
        if self.points[0].time >= t {
            return (self.typed(self.point_value(0, pf)), false);
        }
        let l = self.search(t);
        let r = l + 1;
        let (pl, pr) = (&self.points[l], &self.points[r]);
        let divisor = pr.time - pl.time;
        let k = if divisor != 0.0 { ((t as f64 - pl.time as f64) / divisor as f64) as f32 } else { 0.0 };
        let k = pr.easing.apply(k);
        let a = self.point_value(l, pf);
        let b = self.point_value(r, pf);
        let v = match self.ty {
            PointType::Float => PValue::F(lerp_unclamped(a.0[0], b.0[0], k)),
            PointType::Vec3 => {
                if pr.smooth {
                    // SmoothVectorLerp: Catmull-Rom over l-1, l, r, r+1
                    let p0 = if l >= 1 { self.point_value(l - 1, pf).0 } else { a.0 };
                    let p3 = if r + 1 < n { self.point_value(r + 1, pf).0 } else { b.0 };
                    let tt = k * k;
                    let ttt = tt * k;
                    let q0 = -ttt + 2.0 * tt - k;
                    let q1 = 3.0 * ttt - 5.0 * tt + 2.0;
                    let q2 = -3.0 * ttt + 4.0 * tt + k;
                    let q3 = ttt - tt;
                    let c = |i: usize| 0.5 * (p0[i] * q0 + a.0[i] * q1 + b.0[i] * q2 + p3[i] * q3);
                    PValue::V3(Vec3::new(c(0), c(1), c(2)))
                } else {
                    PValue::V3(Vec3::new(lerp_unclamped(a.0[0], b.0[0], k), lerp_unclamped(a.0[1], b.0[1], k), lerp_unclamped(a.0[2], b.0[2], k)))
                }
            }
            PointType::Vec4 => {
                if pr.hsv {
                    // per-channel HSV lerp, no hue wrap or clamp; alpha linear
                    let ha = rgb_to_hsv(a.0[0], a.0[1], a.0[2]);
                    let hb = rgb_to_hsv(b.0[0], b.0[1], b.0[2]);
                    let rgb = hsv_to_rgb(lerp_unclamped(ha[0], hb[0], k), lerp_unclamped(ha[1], hb[1], k), lerp_unclamped(ha[2], hb[2], k));
                    PValue::V4(Vec4::new(rgb[0], rgb[1], rgb[2], lerp_unclamped(a.0[3], b.0[3], k)))
                } else {
                    PValue::V4(Vec4::new(
                        lerp_unclamped(a.0[0], b.0[0], k),
                        lerp_unclamped(a.0[1], b.0[1], k),
                        lerp_unclamped(a.0[2], b.0[2], k),
                        lerp_unclamped(a.0[3], b.0[3], k),
                    ))
                }
            }
            PointType::Quat => PValue::Q(slerp_unclamped(a.1, b.1, k)),
        };
        (v, false)
    }

    #[inline]
    pub fn at(&self, t: f32, pf: &ProviderFrame) -> PValue {
        self.interpolate(t, pf).0
    }
}

/// Quaternion.SlerpUnclamped: the short way, extrapolating outside [0, 1]; nearly equal ends lerp.
pub fn slerp_unclamped(a: Quat, b: Quat, t: f32) -> Quat {
    let (ax, ay, az, aw) = (a.x as f64, a.y as f64, a.z as f64, a.w as f64);
    let (mut bx, mut by, mut bz, mut bw) = (b.x as f64, b.y as f64, b.z as f64, b.w as f64);
    let t = t as f64;
    let mut cos = ax * bx + ay * by + az * bz + aw * bw;
    if cos < 0.0 {
        bx = -bx;
        by = -by;
        bz = -bz;
        bw = -bw;
        cos = -cos;
    }
    if cos >= 1.0 {
        return a;
    }
    let sqr_sin = 1.0 - cos * cos;
    if sqr_sin <= f64::from(f32::EPSILON) {
        let s = 1.0 - t;
        let q = Quat::from_xyzw((s * ax + t * bx) as f32, (s * ay + t * by) as f32, (s * az + t * bz) as f32, (s * aw + t * bw) as f32);
        return q.normalize();
    }
    let sin = sqr_sin.sqrt();
    let half = sin.atan2(cos);
    let ra = ((1.0 - t) * half).sin() / sin;
    let rb = (t * half).sin() / sin;
    Quat::from_xyzw((ax * ra + bx * rb) as f32, (ay * ra + by * rb) as f32, (az * ra + bz * rb) as f32, (aw * ra + bw * rb) as f32)
}

/// UnityEngine.Color.RGBToHSV.
pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> [f32; 3] {
    let helper = |offset: f32, dominant: f32, one: f32, two: f32| -> [f32; 3] {
        let v = dominant;
        if v == 0.0 {
            return [0.0, 0.0, v];
        }
        let small = if one > two { two } else { one };
        let diff = v - small;
        let (mut h, s) = if diff != 0.0 { (offset + (one - two) / diff, diff / v) } else { (offset + (one - two), 0.0) };
        h /= 6.0;
        if h < 0.0 {
            h += 1.0;
        }
        [h, s, v]
    };
    if b > g && b > r {
        helper(4.0, b, r, g)
    } else if g > r {
        helper(2.0, g, b, r)
    } else {
        helper(0.0, r, g, b)
    }
}

/// UnityEngine.Color.HSVToRGB (hdr): no hue wrap and no clamp; a sector outside -1..=6 gives black.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    if s == 0.0 {
        return [v, v, v];
    }
    if v == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let num = h * 6.0;
    let sector = num.floor();
    let f = num - sector;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match sector as i64 {
        0 | 6 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        5 | -1 => [v, p, q],
        _ => [0.0, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(v: Value, ty: PointType) -> Option<PointDef> {
        PointDef::parse(&v.to_string(), ty, &mut Providers::default())
    }

    #[test]
    fn static_point_fast_path() {
        fn elems(text: &str) -> Vec<Elem<'_>> {
            struct V<'s, 'a>(&'s mut Vec<Elem<'a>>);
            impl<'de> Visitor<'de> for V<'_, 'de> {
                type Value = ();
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a list")
                }
                fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
                    while seq.next_element_seed(Push(&mut *self.0))?.is_some() {}
                    Ok(())
                }
            }
            let mut out = Vec::new();
            serde_json::Deserializer::from_str(text).deserialize_seq(V(&mut out)).unwrap();
            out
        }
        let point = |v: Value, ty: PointType| static_point(&elems(&v.to_string()), ty);
        // flags anywhere among the numbers; the first ease* flag; bools are values
        let p = point(json!([1, "splineCatmullRom", 2, true, "easeInQuad", "easeOutQuad", 0.5]), PointType::Vec3).unwrap().unwrap();
        assert_eq!((p.src.clone(), p.time, p.easing, p.smooth, p.hsv), (Src::Static([1.0, 2.0, 1.0, 0.0]), 0.5, Easing::InQuad, true, false));
        // the general path's point for the same list (and the definition parse takes the fast one)
        let list = json!([1, "splineCatmullRom", 2, true, "easeInQuad", "easeOutQuad", 0.5]);
        let general = general_point(list.as_array().unwrap(), PointType::Vec3, &mut Providers::default()).unwrap();
        assert_eq!(general, (p.clone(), false));
        assert_eq!(parse(json!([list]), PointType::Vec3).unwrap().points[0], p);
        // a flat list is one point at time 0, a list of points with anything else in it throws
        assert_eq!(parse(json!([1, 2, 3]), PointType::Vec3).unwrap().point_time(0), 0.0);
        assert!(parse(json!([[0, 0, 0, 0], 5]), PointType::Vec3).is_none());
        assert!(parse(json!([]), PointType::Float).is_none());
        assert!(parse(json!({"a": 1}), PointType::Float).is_none());
        // providers, modifiers and other counts go to the general path; an unknown easing throws
        assert_eq!(point(json!(["baseHeadPosition", 0]), PointType::Vec3), Some(None));
        assert_eq!(point(json!([1, 2, 3, 0, [1, 1, 1, "opAdd"]]), PointType::Vec3), Some(None));
        assert_eq!(point(json!([1, 2, 0]), PointType::Vec3), Some(None));
        assert_eq!(point(json!([1, 2, 3, 4, 0]), PointType::Vec3), Some(None));
        assert_eq!(point(json!([1, 2, 3, 0, "easeNope"]), PointType::Vec3), None);
    }

    #[test]
    fn null_reads_as_zero() {
        let pf = ProviderFrame::default();
        // the fast path
        let d = parse(json!([[null, -28, 69, 0]]), PointType::Vec3).unwrap();
        assert_eq!((d.count(), d.at(0.5, &pf)), (1, PValue::V3(Vec3::new(0.0, -28.0, 69.0))));
        // a null time, a flat list, the general path (a modifier) and a modifier's own values
        assert_eq!(parse(json!([[3, null]]), PointType::Float).unwrap().point_time(0), 0.0);
        assert_eq!(parse(json!([null, 5, 1]), PointType::Vec3).unwrap().at(0.0, &pf).v3(), Vec3::new(0.0, 5.0, 1.0));
        let d = parse(json!([[1, null, 3, 0, [null, 2, 1, "opAdd"]]]), PointType::Vec3).unwrap();
        assert_eq!(d.at(0.0, &pf).v3(), Vec3::new(1.0, 2.0, 4.0));
        // an object still throws, as does a null in place of a point
        assert!(parse(json!([[1, {"a": 1}, 3, 0]]), PointType::Vec3).is_none());
        assert!(parse(json!([[0, 0], null]), PointType::Float).is_none());
    }

    #[test]
    fn flat_list_and_points() {
        let pf = ProviderFrame::default();
        let d = parse(json!([1, 2, 3]), PointType::Vec3).unwrap();
        assert_eq!(d.count(), 1);
        assert_eq!(d.at(0.7, &pf), PValue::V3(Vec3::new(1.0, 2.0, 3.0)));
        // linear between points, clamped outside, the RIGHT point's easing
        let d = parse(json!([[0, 0, 0, 0], [10, 0, 0, 0.5, "easeInQuad"], [10, 20, 0, 1]]), PointType::Vec3).unwrap();
        assert_eq!(d.at(-1.0, &pf).v3(), Vec3::ZERO);
        assert_eq!(d.at(0.25, &pf).v3(), Vec3::new(2.5, 0.0, 0.0));
        assert_eq!(d.at(0.75, &pf).v3(), Vec3::new(10.0, 10.0, 0.0));
        assert_eq!(d.at(2.0, &pf).v3(), Vec3::new(10.0, 20.0, 0.0));
        assert!(d.interpolate(1.0, &pf).1);
        // flags anywhere, values in order
        let d = parse(json!([[0, "easeOutQuad", 5], [1, 1]]), PointType::Float).unwrap();
        assert_eq!(d.point_time(0), 5.0);
        // too few numbers, an unknown easing, an unknown provider
        assert!(parse(json!([[0, 0, 0]]), PointType::Vec3).is_none());
        assert!(parse(json!([[0, 0, 0, 0, "easeWobble"]]), PointType::Vec3).is_none());
        assert!(parse(json!([["baseNothing", 0]]), PointType::Float).is_none());
    }

    #[test]
    fn catmull_rom_and_hsv() {
        let pf = ProviderFrame::default();
        // the curve passes through the points
        let d = parse(json!([[0, 0, 0, 0], [1, 1, 0, 0.5, "splineCatmullRom"], [2, 0, 0, 1, "splineCatmullRom"]]), PointType::Vec3).unwrap();
        assert!((d.at(0.5, &pf).v3() - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-6);
        // midway in the first segment, p0 = pa
        let v = d.at(0.25, &pf).v3();
        let (t, tt, ttt) = (0.5f32, 0.25f32, 0.125f32);
        let q0 = -ttt + 2.0 * tt - t;
        let q1 = 3.0 * ttt - 5.0 * tt + 2.0;
        let q2 = -3.0 * ttt + 4.0 * tt + t;
        let q3 = ttt - tt;
        let want = 0.5 * (Vec3::ZERO * q0 + Vec3::ZERO * q1 + Vec3::new(1.0, 1.0, 0.0) * q2 + Vec3::new(2.0, 0.0, 0.0) * q3);
        assert!((v - want).length() < 1e-6, "{v} {want}");
        // lerpHSV red -> blue: hue 0 -> 0.6667 unclamped, green at 0.5
        let d = parse(json!([[1, 0, 0, 1, 0], [0, 0, 1, 0, 1, "lerpHSV"]]), PointType::Vec4).unwrap();
        let c = d.at(0.5, &pf).v4();
        let h = rgb_to_hsv(c.x, c.y, c.z);
        assert!((h[0] - 1.0 / 3.0).abs() < 1e-5, "{c} {h:?}");
        assert!((c.w - 0.5).abs() < 1e-6);
    }

    #[test]
    fn quaternions_and_modifiers() {
        let pf = ProviderFrame::default();
        let d = parse(json!([[0, 0, 0, 0], [0, 90, 0, 1]]), PointType::Quat).unwrap();
        let q = d.at(0.5, &pf).q();
        assert!(q.dot(euler_deg(0.0, 45.0, 0.0)).abs() > 0.999_999);
        // modifiers aggregate left to right: ([1, 2, 3] + [1, 1, 1]) * [2, 2, 2]
        let d = parse(json!([[1, 2, 3, 0, [1, 1, 1, "opAdd"], [2, 2, 2, "opMul"]]]), PointType::Vec3).unwrap();
        assert_eq!(d.at(0.0, &pf).v3(), Vec3::new(4.0, 6.0, 8.0));
        // a quaternion modifier works on the euler vector
        let d = parse(json!([[0, 45, 0, 0, [0, 45, 0, "opAdd"]]]), PointType::Quat).unwrap();
        assert!(d.at(0.0, &pf).q().dot(euler_deg(0.0, 90.0, 0.0)).abs() > 0.999_999);
        // a modifier needs exactly one operation
        assert!(parse(json!([[1, 0, [1, "opAdd", "opMul"]]]), PointType::Float).is_none());
    }

    #[test]
    fn providers_feed_points() {
        let mut providers = Providers::default();
        let d = PointDef::parse(&json!([["baseHeadPosition.xz", 7, 0]]).to_string(), PointType::Vec3, &mut providers).unwrap();
        assert!(d.dynamic);
        let pf = ProviderFrame { time: 0.0, values: vec![[1.5, -2.0, 0.0, 0.0]] };
        assert_eq!(d.at(0.0, &pf).v3(), Vec3::new(1.5, -2.0, 7.0));
    }

    #[test]
    fn slerp_extrapolates_and_takes_the_short_way() {
        let a = Quat::IDENTITY;
        let b = euler_deg(0.0, 90.0, 0.0);
        assert!(slerp_unclamped(a, b, 2.0).dot(euler_deg(0.0, 180.0, 0.0)).abs() > 0.999_99);
        // -b is the same rotation
        assert!(slerp_unclamped(a, -b, 0.5).dot(euler_deg(0.0, 45.0, 0.0)).abs() > 0.999_999);
        assert_eq!(hsv_to_rgb(0.0, 0.0, 0.5), [0.5, 0.5, 0.5]);
        assert_eq!(hsv_to_rgb(7.5, 1.0, 1.0), [0.0, 0.0, 0.0]);
    }
}
