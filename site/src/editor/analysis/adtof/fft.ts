export class RealFft {
  readonly n: number;
  private readonly half: number;
  private readonly rev: Uint32Array;
  private readonly cos: Float64Array;
  private readonly sin: Float64Array;
  private readonly wr: Float64Array;
  private readonly wi: Float64Array;
  private readonly re: Float64Array;
  private readonly im: Float64Array;

  constructor(n: number) {
    if (n < 4 || (n & (n - 1)) !== 0)
      throw new Error(`RealFft: ${n} is not a power of two`);
    this.n = n;
    const m = n >> 1;
    this.half = m;
    const bits = Math.log2(m);
    this.rev = new Uint32Array(m);
    for (let i = 0; i < m; i++) {
      let r = 0;
      for (let b = 0; b < bits; b++) r |= ((i >> b) & 1) << (bits - 1 - b);
      this.rev[i] = r;
    }
    this.cos = new Float64Array(m >> 1);
    this.sin = new Float64Array(m >> 1);
    for (let k = 0; k < m >> 1; k++) {
      this.cos[k] = Math.cos((2 * Math.PI * k) / m);
      this.sin[k] = -Math.sin((2 * Math.PI * k) / m);
    }
    this.wr = new Float64Array(m + 1);
    this.wi = new Float64Array(m + 1);
    for (let k = 0; k <= m; k++) {
      this.wr[k] = Math.cos((2 * Math.PI * k) / n);
      this.wi[k] = -Math.sin((2 * Math.PI * k) / n);
    }
    this.re = new Float64Array(m);
    this.im = new Float64Array(m);
  }

  magnitudes(input: Float64Array, out: Float64Array): void {
    const { half: m, re, im, rev } = this;
    for (let i = 0; i < m; i++) {
      const r = rev[i];
      re[r] = input[2 * i];
      im[r] = input[2 * i + 1];
    }
    for (let size = 2; size <= m; size <<= 1) {
      const halfSize = size >> 1;
      const step = m / size;
      for (let start = 0; start < m; start += size) {
        for (let j = 0; j < halfSize; j++) {
          const c = this.cos[j * step];
          const s = this.sin[j * step];
          const a = start + j;
          const b = a + halfSize;
          const tr = re[b] * c - im[b] * s;
          const ti = re[b] * s + im[b] * c;
          re[b] = re[a] - tr;
          im[b] = im[a] - ti;
          re[a] += tr;
          im[a] += ti;
        }
      }
    }
    const count = Math.min(out.length, m + 1);
    for (let k = 0; k < count; k++) {
      const a = re[k % m];
      const b = im[k % m];
      const c = re[(m - k) % m];
      const d = im[(m - k) % m];
      const er = 0.5 * (a + c);
      const ei = 0.5 * (b - d);
      const or = 0.5 * (b + d);
      const oi = -0.5 * (a - c);
      const xr = er + this.wr[k] * or - this.wi[k] * oi;
      const xi = ei + this.wr[k] * oi + this.wi[k] * or;
      out[k] = Math.sqrt(xr * xr + xi * xi);
    }
  }
}
