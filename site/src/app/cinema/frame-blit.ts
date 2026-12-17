// An importExternalTexture blit: Firefox refuses video elements and VideoFrames as copyExternalImageToTexture sources.
const BLIT_WGSL = `
@group(0) @binding(0) var frame: texture_external;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
	let x = f32((i << 1u) & 2u);
	let y = f32(i & 2u);
	return vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
	return vec4f(textureLoad(frame, vec2u(p.xy)).rgb, 1.0);
}`;

export class FrameBlit {
  readonly device: GPUDevice;
  readonly #pipeline: GPURenderPipeline;
  readonly #views = new WeakMap<GPUTexture, GPUTextureView>();

  constructor(device: GPUDevice) {
    this.device = device;
    const module = device.createShaderModule({
      label: "cinema frame",
      code: BLIT_WGSL,
    });
    this.#pipeline = device.createRenderPipeline({
      label: "cinema frame",
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: {
        module,
        entryPoint: "fs",
        targets: [{ format: "rgba8unorm" }],
      },
      primitive: { topology: "triangle-list" },
    });
  }

  draw(video: HTMLVideoElement | VideoFrame, texture: GPUTexture) {
    const device = this.device;
    let view = this.#views.get(texture);
    if (!view)
      this.#views.set(
        texture,
        (view = texture.createView({ format: "rgba8unorm" })),
      );
    const group = device.createBindGroup({
      layout: this.#pipeline.getBindGroupLayout(0),
      entries: [
        {
          binding: 0,
          resource: device.importExternalTexture({ source: video }),
        },
      ],
    });
    const encoder = device.createCommandEncoder({ label: "cinema frame" });
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        { view, loadOp: "clear", clearValue: [0, 0, 0, 1], storeOp: "store" },
      ],
    });
    pass.setPipeline(this.#pipeline);
    pass.setBindGroup(0, group);
    pass.draw(3);
    pass.end();
    device.queue.submit([encoder.finish()]);
  }
}
