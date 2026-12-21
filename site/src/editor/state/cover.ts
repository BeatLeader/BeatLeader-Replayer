const JPG = [0xff, 0xd8, 0xff];
const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

const startsWith = (bytes: Uint8Array, magic: number[]) =>
  magic.every((b, i) => bytes[i] === b);

export async function jpgOrPng(
  file: Blob,
): Promise<{ bytes: Uint8Array; converted: boolean }> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (startsWith(bytes, JPG) || startsWith(bytes, PNG))
    return { bytes, converted: false };
  let image: ImageBitmap;
  try {
    image = await createImageBitmap(file);
  } catch {
    throw new Error("not an image");
  }
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext("2d")!;
  context.drawImage(image, 0, 0);
  image.close();
  const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
  let opaque = true;
  for (let i = 3; i < data.length && opaque; i += 4) opaque = data[i] === 255;
  const blob = await canvas.convertToBlob(
    opaque ? { type: "image/jpeg", quality: 0.9 } : { type: "image/png" },
  );
  return { bytes: new Uint8Array(await blob.arrayBuffer()), converted: true };
}
