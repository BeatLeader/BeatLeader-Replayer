use std::fmt::Write;

#[derive(Debug, Clone)]
pub enum Value {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Floats(Vec<f32>),
    Words(Vec<u32>),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Obj(Vec<(String, Value)>),
}

static NULL_ARR: Vec<Value> = Vec::new();

/// A Value per element made a streamed clip's millions of words the slowest part of a conversion.
pub const WORDS_MIN: usize = 1024;

impl Value {
    pub fn words(&self, name: &str) -> Vec<u32> {
        match self.get(name) {
            Some(Value::Words(w)) => w.clone(),
            Some(Value::Array(a)) => a.iter().map(|v| v.as_i64() as u32).collect(),
            _ => Vec::new(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Obj(f) => f.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn path(&self, path: &str) -> Option<&Value> {
        let mut v = self;
        for p in path.split('.') {
            v = v.get(p)?;
        }
        Some(v)
    }

    pub fn float(&self, name: &str) -> f32 {
        self.get(name).map(|v| v.as_f64() as f32).unwrap_or(0.0)
    }

    pub fn int(&self, name: &str) -> i64 {
        self.get(name).map(|v| v.as_i64()).unwrap_or(0)
    }

    pub fn string(&self, name: &str) -> &str {
        self.get(name).and_then(|v| v.as_str()).unwrap_or("")
    }

    pub fn array(&self, name: &str) -> &[Value] {
        match self.get(name) {
            Some(Value::Array(a)) => a,
            _ => &NULL_ARR,
        }
    }

    pub fn bytes(&self, name: &str) -> &[u8] {
        match self.get(name) {
            Some(Value::Bytes(b)) => b,
            _ => &[],
        }
    }

    pub fn as_f64(&self) -> f64 {
        match self {
            Value::Float(f) => *f,
            Value::Int(i) => *i as f64,
            Value::UInt(u) => *u as f64,
            Value::Bool(b) => *b as i32 as f64,
            _ => 0.0,
        }
    }

    pub fn as_i64(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            Value::UInt(u) => *u as i64,
            Value::Float(f) => *f as i64,
            Value::Bool(b) => *b as i64,
            _ => 0,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_array(&self) -> &[Value] {
        match self {
            Value::Array(a) => a,
            _ => &NULL_ARR,
        }
    }

    pub fn fields(&self) -> &[(String, Value)] {
        match self {
            Value::Obj(f) => f,
            _ => &[],
        }
    }

    pub fn pptr(&self) -> (i64, i64) {
        (self.int("m_FileID"), self.int("m_PathID"))
    }

    pub fn vec3(&self) -> [f32; 3] {
        [self.float("x"), self.float("y"), self.float("z")]
    }

    pub fn vec4(&self) -> [f32; 4] {
        [
            self.float("x"),
            self.float("y"),
            self.float("z"),
            self.float("w"),
        ]
    }

    pub fn color(&self) -> [f32; 4] {
        [
            self.float("r"),
            self.float("g"),
            self.float("b"),
            self.float("a"),
        ]
    }

    pub fn summary(&self, depth: usize, max_items: usize) -> String {
        let mut out = String::new();
        let _ = self.summary_into(&mut out, depth, max_items);
        out
    }

    fn summary_into(&self, out: &mut String, depth: usize, max_items: usize) -> std::fmt::Result {
        match self {
            Value::Bool(b) => write!(out, "{b}"),
            Value::Int(i) => write!(out, "{i}"),
            Value::UInt(u) => write!(out, "{u}"),
            Value::Float(f) => write!(out, "{}", *f as f32),
            Value::Str(s) => write!(out, "{:?}", if s.len() > 200 { &s[..200] } else { s }),
            Value::Bytes(b) => write!(out, "<{} bytes>", b.len()),
            Value::Floats(f) => write!(out, "<{} floats>", f.len()),
            Value::Words(w) => write!(out, "<{} words>", w.len()),
            Value::Array(a) if depth == 0 => write!(out, "[{} items]", a.len()),
            Value::Map(m) if depth == 0 => write!(out, "{{map {} }}", m.len()),
            Value::Obj(_) if depth == 0 => write!(out, "{{..}}"),
            Value::Array(a) => {
                out.push('[');
                for (k, v) in a.iter().take(max_items).enumerate() {
                    if k > 0 {
                        out.push_str(", ");
                    }
                    v.summary_into(out, depth - 1, max_items)?;
                }
                if a.len() > max_items {
                    write!(out, ", ... {} items", a.len())?;
                }
                write!(out, "]")
            }
            Value::Map(m) => {
                out.push_str("{map ");
                for (k, (a, b)) in m.iter().take(max_items).enumerate() {
                    if k > 0 {
                        out.push_str(", ");
                    }
                    a.summary_into(out, depth - 1, max_items)?;
                    out.push_str(": ");
                    b.summary_into(out, depth - 1, max_items)?;
                }
                if m.len() > max_items {
                    write!(out, ", ... {} pairs", m.len())?;
                }
                write!(out, "}}")
            }
            Value::Obj(f) => {
                out.push('{');
                for (k, (n, v)) in f.iter().enumerate() {
                    if k > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(n);
                    out.push_str(": ");
                    v.summary_into(out, depth - 1, max_items)?;
                }
                write!(out, "}}")
            }
        }
    }
}
