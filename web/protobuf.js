// The TA schemas use varints, floats, doubles and length-delimited fields. Unknown fields are skipped so a newer
// publisher can add fields without breaking a viewer. 64-bit values stay exact until converted to safe numbers.

const utf8 = new TextDecoder('utf-8', {fatal: true});
const EMPTY = new Uint8Array(0);
const MAX_DEPTH = 64;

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
		const value = size === 4 ? this.view.getFloat32(at, true) : this.view.getFloat64(at, true);
		if (!Number.isFinite(value)) throw new Error('non-finite protobuf float');
		return value;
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

export function signed(value) {
	return safeNumber((value >> 1n) ^ -(value & 1n));
}

function defaultValue(type, schema) {
	if (schema[type]) return undefined;
	if (type === 'string') return '';
	if (type === 'bytes') return EMPTY;
	if (type === 'bool') return false;
	return 0;
}

export function decode(schema, type, bytes, depth = 0) {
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
		let value;
		if (schema[kind]) value = decode(schema, kind, r.block(), depth + 1);
		else if (kind === 'string') value = utf8.decode(r.block());
		else if (kind === 'bytes') value = r.block();
		else if (kind === 'float' || kind === 'double') value = r.float(kind === 'float' ? 4 : 8);
		else {
			const raw = r.varint();
			value = kind === 'bool' ? raw !== 0n : kind.startsWith('sint') ? signed(raw) : safeNumber(kind === 'int32' ? BigInt.asIntN(32, raw) : kind === 'int64' ? BigInt.asIntN(64, raw) : raw);
		}
		if (mode === 'repeated') out[name].push(value);
		else out[name] = value;
	}
	return out;
}
