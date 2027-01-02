import { colorScheme } from "nsh";

/** Stroke icons shared with the Rust screens, tinted for the current appearance. */
const PATHS = {
  chevron: "m9 6 6 6-6 6",
  back: "m15 6-6 6 6 6",
  check: "M20 6 9 17l-5-5",
  monitor: "M2 3h20v14H2zM8 21h8m-4-4v4",
  phone: "M7 2h10v20H7zM11 18h2",
  plus: "M12 5v14M5 12h14",
  bell: "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9",
  settings: "M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7Z",
  external: "M8 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3M14 3h7v7m0-7L10 14",
  update: "M21 12a9 9 0 1 1-2.64-6.36M21 3v6h-6",
  mic: "M12 2a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3ZM5 11a7 7 0 0 0 14 0M12 18v4",
  unpair: "M3 3l18 18M6 12l-2 2a4 4 0 1 0 6 6l2-2M12 6l2-2a4 4 0 1 1 6 6l-2 2",
  close: "m6 6 12 12M18 6 6 18",
  clipboard: "M8 2h8v4H8zM16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2M9 12h6M9 16h4",
  link: "M9 15l6-6M7 11l-3 3a4 4 0 1 0 6 6l3-3M11 7l3-3a4 4 0 1 1 6 6l-3 3",
  lock: "M3 11h18v11H3zM7 11V7a5 5 0 0 1 10 0v4",
  warning: "M12 9v4m0 4h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z",
  qr: "M3 8V3h5m8 0h5v5M3 16v5h5m8 0h5v-5M2 12h20",
  search: "M10.3 17.1a6.8 6.8 0 1 0 0-13.6 6.8 6.8 0 0 0 0 13.6ZM15.5 15.5 21 21",
  edit: "M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z",
  pin: "M6 3h12M8 3v7l-4 5h16l-4-5V3M12 15v7",
  archive: "M3 3h18v5H3zM5 8v13h14V8M10 12h4",
  trash: "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",
  shield: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1zM9 12l2 2 4-4",
  signal: "M14.5 3.65A8.6 8.6 0 1 0 20.4 11",
  folder: "M4 20a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z",
  folderOpen: "M2 17V6a2 2 0 0 1 2-2h5l2 3h8a2 2 0 0 1 2 2v2M2 17.5 5 11h17l-3 7a3 3 0 0 1-2.8 2H4a2 2 0 0 1-2-2.5Z",
  chat: "M4 18V6a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3H9l-5 3zM8 8h9m-9 5h5",
  arrowUp: "M12 19V5m-7 7 7-7 7 7",
  listPlus: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01M16 20v-6m-3 3h6",
  stop: "M6 6h12v12H6z",
  terminal: "m4 5 7 7-7 7m9-1h7",
  pen: "m4 16-1 5 5-1L21 7l-4-4ZM14 6l4 4",
  spark: "M12 2l2.4 6.6L21 11l-6.6 2.4L12 20l-2.4-6.6L3 11l6.6-2.4L12 2Z",
  file: "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6",
  copy: "M8 8h12v12H8zM4 16V4h12",
  copyCheck: "M20 6 9 17l-5-5",
  eye: "M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  clock: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 6v6l4 2",
  image: "M6 3h12a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3ZM8.5 8.5a1.5 1.5 0 1 1 0 3 1.5 1.5 0 0 1 0-3ZM21 15l-5-5L5 21",
} as const;

export type IconName = keyof typeof PATHS;

export const INK_TONE = { light: "#312f2c", dark: "#fff9ef" };
/** Fixed light ink for icons on surfaces that stay dark in both appearances. */
export const IVORY_TONE = { light: "#fff9ef", dark: "#fff9ef" };
export const MUTED_TONE = { light: "#68645d", dark: "#c3bdb3" };
export const ACCENT_TONE = { light: "#8c4306", dark: "#ffb369" };
export const DANGER_TONE = { light: "#ad3733", dark: "#ffada5" };
export const BUTTON_TONE = { light: "#ffffff", dark: "#ffffff" };

export type IconTone = { light: string; dark: string };

export function toneColor(tone: IconTone): string {
  return colorScheme() === "dark" ? tone.dark : tone.light;
}

export function svgData(inner: string, tone: IconTone = INK_TONE): string {
  const color = toneColor(tone);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

export function iconData(name: IconName, tone: IconTone = INK_TONE): string {
  return svgData(`<path d="${PATHS[name]}"/>`, tone);
}

/** Tints SVG markup produced by the Rust icon modules with the active appearance. */
export function rawIconData(markup: string, tone: IconTone = MUTED_TONE): string {
  if (!markup) return "";
  return `data:image/svg+xml;utf8,${encodeURIComponent(markup.replace(/currentColor/g, toneColor(tone)))}`;
}
