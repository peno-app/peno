import { colorScheme } from "nsh";

/** Stroke icons shared with the Rust screens, tinted for the current appearance. */
const PATHS = {
  chevron: "m9 6 6 6-6 6",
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
} as const;

export type IconName = keyof typeof PATHS;

export const INK_TONE = { light: "#312f2c", dark: "#fff9ef" };
export const MUTED_TONE = { light: "#68645d", dark: "#c3bdb3" };
export const ACCENT_TONE = { light: "#8c4306", dark: "#ffb369" };
export const DANGER_TONE = { light: "#ad3733", dark: "#ffada5" };

export function iconData(name: IconName, tone: { light: string; dark: string }): string {
  const color = colorScheme() === "dark" ? tone.dark : tone.light;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="${PATHS[name]}"/></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}
