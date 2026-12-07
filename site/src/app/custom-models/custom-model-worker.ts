// Uploaded bundles stay in this worker. Models and shaders use the ordinary Vivify converter; scripts never run.
import init, { convert_custom } from "../pkg-vivify/bsr_vivify_web.js";

export interface CustomModelRequest {
  kind: string;
  bytes: ArrayBuffer;
}

export type CustomModelAnswer =
  | { pack: ArrayBuffer; error?: undefined }
  | { error: string; pack?: undefined };

const post = (message: CustomModelAnswer, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

self.onmessage = async ({ data }: MessageEvent<CustomModelRequest>) => {
  try {
    await init();
    const pack = convert_custom(data.kind, new Uint8Array(data.bytes));
    post({ pack: pack.buffer as ArrayBuffer }, [pack.buffer]);
  } catch (error) {
    post({ error: String((error as Error).message || error) });
  }
};
