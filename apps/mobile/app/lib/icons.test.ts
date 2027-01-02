import { expect, test } from "nsh/test";
import { BUTTON_TONE, iconData } from "./icons";

const luma = (hex: string) => {
  const value = hex.replace("#", "");
  const channel = (index: number) => {
    const c = parseInt(value.slice(index * 2, index * 2 + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(0) + 0.7152 * channel(1) + 0.0722 * channel(2);
};

const contrast = (a: string, b: string) => {
  const l1 = luma(a);
  const l2 = luma(b);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
};

// `primary` / `primary-foreground` in `apps/peno-ui/theme.json`.
test("primary button icon tone inverts with the theme and contrasts with primary", () => {
  expect(BUTTON_TONE.light).toBe("#fff9ef");
  expect(BUTTON_TONE.dark).toBe("#312f2c");
  expect(contrast(BUTTON_TONE.light, "#312f2c") >= 4.5).toBe(true);
  expect(contrast(BUTTON_TONE.dark, "#fff9ef") >= 4.5).toBe(true);
});

test("iconData tints a Lucide data URI with an encoded color", () => {
  const uri = iconData("plus", BUTTON_TONE);
  expect(uri.startsWith("data:image/svg+xml,")).toBe(true);
  expect(uri.includes("currentColor")).toBe(false);
  expect(uri.includes("%23")).toBe(true);
});
