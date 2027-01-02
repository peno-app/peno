import { colorScheme } from "nsh";
import {
  Archive,
  ArrowUp,
  Bell,
  Check,
  ChevronLeft,
  ChevronRight,
  ClipboardList,
  Clock,
  Copy,
  Ellipsis,
  ExternalLink,
  Eye,
  FileText,
  Folder,
  FolderOpen,
  Image,
  Link,
  ListPlus,
  LoaderCircle,
  Lock,
  MessageSquare,
  Mic,
  Monitor,
  Pencil,
  Pin,
  Plus,
  QrCode,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  Smartphone,
  Sparkle,
  Square,
  SquarePen,
  Terminal,
  Trash,
  TriangleAlert,
  Unplug,
  X,
} from "nsh-icon-lucide";

/** Lucide UI icons from `nsh-icon-lucide`, keyed by Peno's semantic names. */
const LUCIDE = {
  chevron: ChevronRight,
  back: ChevronLeft,
  check: Check,
  monitor: Monitor,
  phone: Smartphone,
  plus: Plus,
  bell: Bell,
  settings: Settings,
  external: ExternalLink,
  update: RefreshCw,
  mic: Mic,
  unpair: Unplug,
  close: X,
  clipboard: ClipboardList,
  link: Link,
  lock: Lock,
  warning: TriangleAlert,
  qr: QrCode,
  search: Search,
  edit: SquarePen,
  pin: Pin,
  archive: Archive,
  trash: Trash,
  shield: ShieldCheck,
  signal: LoaderCircle,
  folder: Folder,
  folderOpen: FolderOpen,
  chat: MessageSquare,
  arrowUp: ArrowUp,
  listPlus: ListPlus,
  stop: Square,
  terminal: Terminal,
  pen: Pencil,
  spark: Sparkle,
  file: FileText,
  copy: Copy,
  copyCheck: Check,
  eye: Eye,
  clock: Clock,
  image: Image,
  more: Ellipsis,
} as const;

export type IconName = keyof typeof LUCIDE;

export const INK_TONE = { light: "#312f2c", dark: "#fff9ef" };
/** Fixed light ink for icons on surfaces that stay dark in both appearances. */
export const IVORY_TONE = { light: "#fff9ef", dark: "#fff9ef" };
export const MUTED_TONE = { light: "#68645d", dark: "#c3bdb3" };
export const ACCENT_TONE = { light: "#8c4306", dark: "#ffb369" };
export const DANGER_TONE = { light: "#ad3733", dark: "#ffada5" };
/** Foreground drawn on `bg-primary` (the `primary-foreground` token); inverts with the theme. */
export const BUTTON_TONE = { light: "#fff9ef", dark: "#312f2c" };

export type IconTone = { light: string; dark: string };

export function toneColor(tone: IconTone): string {
  return colorScheme() === "dark" ? tone.dark : tone.light;
}

/** A Lucide data URI tinted for the current appearance. */
export function iconData(name: IconName, tone: IconTone = INK_TONE): string {
  return LUCIDE[name].replace(/currentColor/g, encodeURIComponent(toneColor(tone)));
}

/** Tints SVG artwork or a Lucide data URI produced by the Rust bridges. */
export function rawIconData(markup: string, tone: IconTone = MUTED_TONE): string {
  if (!markup) return "";
  const color = toneColor(tone);
  if (markup.startsWith("data:image/svg+xml")) {
    return markup.replace(/currentColor/g, encodeURIComponent(color));
  }
  return `data:image/svg+xml;utf8,${encodeURIComponent(markup.replace(/currentColor/g, color))}`;
}
