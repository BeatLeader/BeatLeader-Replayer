// The Rendering tab's hidden frame (src/app/render/in-frame.ts) and a hidden tab get no animation frames to count on.
export const renderFrame = new URLSearchParams(location.search).has(
  "renderFrame",
);
export const noFrames = (): boolean => document.hidden || renderFrame;
