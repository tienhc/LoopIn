export const isIosBuild = (import.meta as ImportMeta & {
  env?: { VITE_LOOPIN_PLATFORM?: string };
}).env?.VITE_LOOPIN_PLATFORM === "ios";
