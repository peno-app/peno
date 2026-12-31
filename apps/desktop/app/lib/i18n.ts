import { locale } from "nsh";

/** Whether the interface shows Simplified Chinese. Reactive. */
export function chinese(): boolean {
  return locale().startsWith("zh");
}

/** The text in the active interface language. Call it in JSX so it follows the locale. */
export function tr(en: string, zh: string): string {
  return chinese() ? zh : en;
}
