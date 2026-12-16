// Local presets (a file or URL on this device) have negative ids, the portal's presets positive ones.
export const isLocalId = (id: number): boolean => id < 0;
export const isPortalId = (id: number): boolean => id > 0;
