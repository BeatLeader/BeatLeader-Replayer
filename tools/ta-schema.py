"""Generate the Rust types and decoders of TournamentAssistant's protobuf messages from the checked-in schemas.

protocols/tarf.proto and protocols/replay_stream.proto -> crates/bsr-format/src/ta/schema.rs, formatted by rustfmt.
The schemas contain no nested declarations; a oneof's members are plain fields (a message sending two keeps both). The
wire format is read in crates/bsr-format/src/ta/wire.rs; no protobuf crate or protoc is needed.
"""
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / 'crates' / 'bsr-format' / 'src' / 'ta' / 'schema.rs'

# proto scalar -> (Rust type, wire.rs reader); the schemas' scalars only
SCALARS = {
    'string': ('String', 'string'),
    'bytes': ('Vec<u8>', 'bytes'),
    'bool': ('bool', 'bool'),
    'float': ('f32', 'float'),
    'double': ('f64', 'double'),
    'int32': ('i32', 'int32'),
    'uint32': ('u32', 'uint32'),
    'int64': ('i64', 'int64'),
    'uint64': ('u64', 'uint64'),
    'sint64': ('i64', 'sint64'),
}


def blocks(source, keyword):
    for match in re.finditer(r'\b' + keyword + r'\s+(\w+)\s*\{', source):
        start = match.end()
        depth = 1
        end = start
        while depth:
            if source[end] == '{':
                depth += 1
            if source[end] == '}':
                depth -= 1
            end += 1
        yield match[1], source[start:end - 1]


def schema(filename):
    source = re.sub(r'//[^\n]*', '', (ROOT / 'protocols' / filename).read_text())
    enums = {}
    for name, body in blocks(source, 'enum'):
        prefix = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', name).upper() + '_'
        values = []
        for value, number in re.findall(r'\b(\w+)\s*=\s*(-?\d+)\s*;', body):
            variant = ''.join(part.capitalize() for part in value.removeprefix(prefix).split('_'))
            values.append((variant, int(number)))
        enums[name] = values
    messages = {}
    for name, body in blocks(source, 'message'):
        fields = []
        for match in re.finditer(r'\b(?:(repeated|optional)\s+)?(\w+)\s+(\w+)\s*=\s*(\d+)', body):
            mode, kind, field, number = match.groups()
            # the name in the page's (and the error texts') camelCase
            camel = re.sub(r'_([a-z])', lambda m: m[1].upper(), field)
            fields.append((match.start(), (int(number), field, camel, kind, mode)))
        for match in re.finditer(r'\bmap\s*<\s*(\w+)\s*,\s*(\w+)\s*>\s*(\w+)\s*=\s*(\d+)', body):
            key, value, field, number = match.groups()
            if (key, value) != ('string', 'string'):
                raise SystemExit(f'{name}.{field}: only map<string, string> is supported')
            camel = re.sub(r'_([a-z])', lambda m: m[1].upper(), field)
            fields.append((match.start(), (int(number), field, camel, 'string', 'map')))
        messages[name] = [field for _, field in sorted(fields)]
    return enums, messages


def enum_code(name, values):
    variants = ''.join(('    #[default]\n' if number == 0 else '') + f'    {variant},\n' for variant, number in values)
    from_arms = ''.join(f'            {number} => {name}::{variant},\n' for variant, number in values)
    value_arms = ''.join(f'            {name}::{variant} => {number},\n' for variant, number in values)
    return (
        f'#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]\n'
        f'pub enum {name} {{\n{variants}    /// A value this schema does not name.\n    Other(i32),\n}}\n\n'
        f'impl From<i32> for {name} {{\n    fn from(value: i32) -> {name} {{\n        match value {{\n{from_arms}'
        f'            other => {name}::Other(other),\n        }}\n    }}\n}}\n\n'
        f'impl {name} {{\n    pub fn value(self) -> i32 {{\n        match self {{\n{value_arms}'
        f'            {name}::Other(other) => other,\n        }}\n    }}\n}}\n'
    )


def message_code(name, fields, enums, messages):
    members = ''
    arms = ''
    for number, field, camel, kind, mode in fields:
        repeated = 'true' if mode == 'repeated' else 'false'
        if kind in messages:
            rust = kind
            read = f'f.message("{camel}", {repeated})?'
        elif kind in enums:
            rust = kind
            read = f'{kind}::from(f.int32("{camel}", {repeated})?)'
        elif kind in SCALARS:
            rust, reader = SCALARS[kind]
            read = f'f.{reader}("{camel}", {repeated})?'
        else:
            raise SystemExit(f'{name}.{field}: unknown type {kind}')
        if mode == 'map':
            # an entry sent again replaces the earlier value, as protobuf maps do
            members += f'    pub {field}: std::collections::BTreeMap<String, String>,\n'
            arms += (
                f'            {number} => {{\n'
                f'                let (key, value) = f.string_entry("{camel}")?;\n'
                f'                self.{field}.insert(key, value);\n'
                f'            }}\n'
            )
        elif mode == 'repeated':
            members += f'    pub {field}: Vec<{rust}>,\n'
            arms += f'            {number} => self.{field}.push({read}),\n'
        elif mode == 'optional' or kind in messages:
            members += f'    pub {field}: Option<{rust}>,\n'
            arms += f'            {number} => self.{field} = Some({read}),\n'
        else:
            members += f'    pub {field}: {rust},\n'
            arms += f'            {number} => self.{field} = {read},\n'
    return (
        f'#[derive(Clone, Debug, Default, PartialEq)]\npub struct {name} {{\n{members}}}\n\n'
        f'impl Message for {name} {{\n    const NAME: &\'static str = "{name}";\n\n'
        f'    fn field(&mut self, number: u32, f: Field<\'_, \'_>) -> Result<bool, WireError> {{\n'
        f'        match number {{\n{arms}            _ => return Ok(false),\n        }}\n        Ok(true)\n    }}\n}}\n'
    )


output = (
    '// Generated by tools/ta-schema.py from protocols/*.proto. Do not edit by hand.\n'
    '//! TournamentAssistant\'s protobuf messages: TARF records (protocols/tarf.proto) and TA live packets\n'
    '//! (protocols/replay_stream.proto). Fields absent from the bytes keep their defaults; message fields and `optional`\n'
    '//! scalars are None until present; a message field sent twice keeps the later message whole (no merge).\n'
)
for module, filename in [('tarf', 'tarf.proto'), ('live', 'replay_stream.proto')]:
    enums, messages = schema(filename)
    parts = [enum_code(n, v) for n, v in enums.items()] + [message_code(n, f, enums, messages) for n, f in messages.items()]
    body = '\n'.join(parts)
    body = '\n'.join(('    ' + line) if line else '' for line in body.split('\n'))
    output += f'\npub mod {module} {{\n    use super::super::wire::{{Field, Message, WireError}};\n\n{body.rstrip()}\n}}\n'
OUT.write_text(output, newline='\n')
subprocess.run(['rustfmt', '--edition', '2021', str(OUT)], check=True)
