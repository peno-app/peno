import { expect, test } from "nsh/test";
import { iconSource } from "../../../peno-ui/src/ui/Icon.tsx";

const PROVIDER_MARKUP =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><circle cx="8.1" cy="8.1" r="1.75"/><circle cx="15.9" cy="8.1" r="1.75"/><circle cx="8.1" cy="15.9" r="1.75"/><circle cx="15.9" cy="15.9" r="1.75"/><path d="M8.1 10h7.8M8.1 14.3h7.8M9.9 10v4.3M14.1 10v4.3"/></svg>';

const SIGNAL_MARKUP =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M14.5 3.65A8.6 8.6 0 1 0 20.4 11" stroke="currentColor" stroke-linecap="round" stroke-width="2.3"/><circle cx="18.6" cy="6.24" r="2.4" fill="#FF8001"/></svg>';

test("encodes raw SVG markup even when it contains an xmlns URL", () => {
  for (const markup of [PROVIDER_MARKUP, SIGNAL_MARKUP]) {
    const uri = iconSource(`\n ${markup}`);
    expect(uri.startsWith("data:image/svg+xml;utf8,")).toBe(true);
    expect(uri.includes("%3Csvg")).toBe(true);
    expect(uri.includes("%23FF8001") || uri.includes("stroke-width%3D%221.5%22")).toBe(true);
    expect(uri.includes("<svg")).toBe(false);
  }
});

test("passes Lucide data URIs, file paths and empty sources through unchanged", () => {
  const lucide = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E";
  expect(iconSource(lucide)).toBe(lucide);
  expect(iconSource("asset:/@nsh-app-peno/logo.png")).toBe("asset:/@nsh-app-peno/logo.png");
  expect(iconSource("/tmp/icon.svg")).toBe("/tmp/icon.svg");
  expect(iconSource("")).toBe("");
});
