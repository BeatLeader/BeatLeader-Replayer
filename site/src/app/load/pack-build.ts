// Which build of an environment pack a device loads, as bsr_pack::TexelFeatures::pack_textures decides natively:
// devices without BC compression (the iPad) load a pack's ASTC build where it has one.

export function loadsAstcBuilds(adapterFeatures: ReadonlySet<string>): boolean {
  return (
    !adapterFeatures.has("texture-compression-bc") &&
    adapterFeatures.has("texture-compression-astc")
  );
}

export type PackFiles = Record<string, string | undefined>;

export function packFile(
  env: string,
  packs: PackFiles,
  astcPacks: PackFiles,
  astc: boolean,
): string | undefined {
  return (astc && astcPacks[env]) || packs[env];
}
