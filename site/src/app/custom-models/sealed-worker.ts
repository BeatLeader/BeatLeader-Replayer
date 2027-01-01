// Opens a sealed model with the module its own site serves. That module can't import anything, so all it can do is turn
// bytes into bytes; this worker makes its requests.

export interface SealedRequest {
  opener: string;
  data: string;
  key: string;
  ticket: string;
}

export type SealedAnswer =
  | { stage: "downloaded" }
  | { pack: ArrayBuffer }
  | { status: number }
  | { error: string };

interface Opener {
  memory: WebAssembly.Memory;
  alloc(length: number): number;
  request(
    ticket: number,
    ticketLength: number,
    random: number,
    randomLength: number,
  ): bigint;
  open(
    answer: number,
    answerLength: number,
    data: number,
    dataLength: number,
  ): bigint;
}

const RANDOM_BYTES = 64;
const MAX_OPENER = 8 << 20;
const MAX_DATA = 256 << 20;
const DOWNLOAD_MS = 60000;

class Refused extends Error {
  readonly status: number;

  constructor(status: number) {
    super(`HTTP ${status}`);
    this.status = status;
  }
}

const post = (message: SealedAnswer, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

async function bytesOf(
  url: string,
  max: number,
  init?: RequestInit,
): Promise<Uint8Array<ArrayBuffer>> {
  const response = await fetch(url, {
    ...init,
    signal: AbortSignal.timeout(DOWNLOAD_MS),
  });
  if (!response.ok) throw new Refused(response.status);
  const bytes = await response.arrayBuffer();
  if (bytes.byteLength > max) throw new Error(`${url} is too big`);
  return new Uint8Array(bytes);
}

async function openerAt(url: string): Promise<Opener> {
  const module = await WebAssembly.compile(await bytesOf(url, MAX_OPENER));
  if (WebAssembly.Module.imports(module).length)
    throw new Error("the opener asks for imports");
  const { exports } = await WebAssembly.instantiate(module);
  return exports as unknown as Opener;
}

async function opened({
  opener: openerUrl,
  data: dataUrl,
  key,
  ticket,
}: SealedRequest): Promise<ArrayBuffer> {
  const dataLoad = bytesOf(dataUrl, MAX_DATA);
  dataLoad.catch(() => {});

  const opener = await openerAt(openerUrl);

  const give = (bytes: Uint8Array): [number, number] => {
    const at = opener.alloc(bytes.length) >>> 0;
    new Uint8Array(opener.memory.buffer, at, bytes.length).set(bytes);
    return [at, bytes.length];
  };
  // the address in the upper half and the length in the lower one; 0 when the module gave up
  const take = (result: bigint): Uint8Array<ArrayBuffer> => {
    const at = Number(BigInt.asUintN(64, result) >> 32n);
    const length = Number(BigInt.asUintN(32, result));
    if (!length) throw new Error("the opener gave no answer");
    return new Uint8Array(
      opener.memory.buffer as ArrayBuffer,
      at,
      length,
    ).slice();
  };

  const random = crypto.getRandomValues(new Uint8Array(RANDOM_BYTES));
  const body = take(
    opener.request(...give(new TextEncoder().encode(ticket)), ...give(random)),
  );
  const [answer, data] = await Promise.all([
    bytesOf(key, MAX_OPENER, { method: "POST", body }),
    dataLoad,
  ]);
  post({ stage: "downloaded" });
  return take(opener.open(...give(answer), ...give(data))).buffer;
}

self.onmessage = async ({ data }: MessageEvent<SealedRequest>) => {
  try {
    const pack = await opened(data);
    post({ pack }, [pack]);
  } catch (error) {
    if (error instanceof Refused) post({ status: error.status });
    else post({ error: String((error as Error).message || error) });
  }
};
