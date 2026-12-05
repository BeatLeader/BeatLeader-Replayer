// The TA schemas use varints, floats, doubles and length-delimited fields. Unknown fields are skipped so a newer
// publisher can add fields without breaking a viewer. 64-bit integers are numbers when exact, else BigInts.
// Floats keep NaN and infinities: consumers check where they need finite values.

const utf8 = new TextDecoder('utf-8', {fatal: true});
const EMPTY = new Uint8Array(0);
const MAX_DEPTH = 64;
// Each two-byte empty message becomes a whole object; real packets and TARF records hold under 1 000.
const MAX_VALUES = 1 << 20;

export class WireReader {
	constructor(bytes) {
		this.bytes = bytes;
		this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
		this.at = 0;
	}

	take(n) {
		if (!Number.isSafeInteger(n) || n < 0 || n > this.bytes.length - this.at) throw new Error('truncated protobuf data');
		const b = this.bytes.subarray(this.at, this.at + n);
		this.at += n;
		return b;
	}

	varint() {
		let value = 0n;
		for (let shift = 0n; shift < 70n; shift += 7n) {
			const b = this.take(1)[0];
			if (shift === 63n && b > 1) throw new Error('protobuf varint exceeds 64 bits');
			value |= BigInt(b & 127) << shift;
			if (!(b & 128)) return value;
		}
		throw new Error('protobuf varint is too long');
	}

	float(size) {
		const at = this.at;
		this.take(size);
		return size === 4 ? this.view.getFloat32(at, true) : this.view.getFloat64(at, true);
	}

	block() {
		return this.take(safeNumber(this.varint()));
	}

	skip(wire) {
		if (wire === 0) this.varint();
		else if (wire === 1) this.take(8);
		else if (wire === 2) this.block();
		else if (wire === 5) this.take(4);
		else throw new Error(`unsupported protobuf wire type ${wire}`);
	}
}

export function safeNumber(value) {
	const n = Number(value);
	if (!Number.isSafeInteger(n)) throw new Error('protobuf integer exceeds exact browser range');
	return n;
}

const zigzag = value => (value >> 1n) ^ -(value & 1n);

export function signed(value) {
	return safeNumber(zigzag(value));
}

function exact(value) {
	const n = Number(value);
	return Number.isSafeInteger(n) ? n : value;
}

function integer(kind, raw) {
	if (kind === 'bool') return raw !== 0n;
	if (kind === 'uint32') return Number(BigInt.asUintN(32, raw));
	if (kind === 'sint32') return Number(zigzag(BigInt.asUintN(32, raw)));
	if (kind === 'int64') return exact(BigInt.asIntN(64, raw));
	if (kind === 'uint64') return exact(raw);
	if (kind === 'sint64') return exact(zigzag(raw));
	// int32 and enums
	return Number(BigInt.asIntN(32, raw));
}

function defaultValue(type, schema) {
	if (schema[type]) return undefined;
	if (type === 'string') return '';
	if (type === 'bytes') return EMPTY;
	if (type === 'bool') return false;
	return 0;
}

export function decode(schema, type, bytes) {
	return message(schema, type, bytes, 0, {values: 0});
}

function message(schema, type, bytes, depth, count) {
	if (depth > MAX_DEPTH) throw new Error('protobuf nesting is too deep');
	const fields = schema[type];
	if (!fields) throw new Error(`unknown protobuf message ${type}`);
	const out = {};
	for (const [name, kind, mode] of Object.values(fields)) out[name] = mode === 'repeated' ? [] : mode === 'optional' ? undefined : defaultValue(kind, schema);
	const r = new WireReader(bytes);
	while (r.at < bytes.length) {
		const tag = safeNumber(r.varint());
		const field = fields[tag >>> 3];
		const wire = tag & 7;
		if (!(tag >>> 3)) throw new Error('invalid protobuf field zero');
		if (!field) {
			r.skip(wire);
			continue;
		}
		const [name, kind, mode] = field;
		const expected = schema[kind] || kind === 'string' || kind === 'bytes' ? 2 : kind === 'float' ? 5 : kind === 'double' ? 1 : 0;
		if (wire !== expected) throw new Error(`wrong protobuf wire type for ${type}.${name}`);
		if ((schema[kind] || mode === 'repeated') && ++count.values > MAX_VALUES) throw new Error(`protobuf ${type} has too many values`);
		let value;
		if (schema[kind]) value = message(schema, kind, r.block(), depth + 1, count);
		else if (kind === 'string') value = utf8.decode(r.block());
		else if (kind === 'bytes') value = r.block();
		else if (kind === 'float' || kind === 'double') value = r.float(kind === 'float' ? 4 : 8);
		else value = integer(kind, r.varint());
		if (mode === 'repeated') out[name].push(value);
		else out[name] = value;
	}
	return out;
}
