/** One icon family: 24pt grid, drawn with `currentColor`. */
function stroke(body: string, width = 1.8): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;
}

export const icons = {
  settings: stroke('<path d="m9.5 3 .7-1h3.6l.7 2 2 .9 2-.7 2.2 2.3-.6 2 1 2 1 .4v3.2l-1.8.7-.9 2 .5 2-2.4 2-2-.7-2 .9-.5 1H10l-.7-1.7-2-.9-2 .5-2.1-2.3.6-2-.9-2-1-.5V10l1.9-.8.9-1.9-.5-2 2.4-2 2 .6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"/>'),
  sun: stroke('<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>'),
  terminal: stroke('<path d="m4 5 7 7-7 7m9 0h7"/>'),
  sliders: stroke('<path d="M3 4h7m4 0h7M3 12h5m4 0h9M3 20h9m4 0h5M14 2v4m-6 4v4m8 4v4"/>'),
  info: stroke('<circle cx="12" cy="12" r="10"/><path d="M12 16v-4m0-4h.01"/>'),
  check: stroke('<path d="m4 12 5 5L20 6"/>', 2),
  close: stroke('<path d="M6 6l12 12M18 6 6 18"/>', 2),
  chevronDown: stroke('<path d="m6 9 6 6 6-6"/>', 2),
  chevronUp: stroke('<path d="m18 15-6-6-6 6"/>', 2),
  chevronRight: stroke('<path d="m9 6 6 6-6 6"/>'),
  refresh: stroke('<path d="M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5"/>'),
  download: stroke('<path d="M12 3v12m-5-5 5 5 5-5M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"/>'),
  shield: stroke('<path d="M12 3 5 6v6c0 4.3 2.9 7.7 7 9 4.1-1.3 7-4.7 7-9V6z"/><path d="m9 12 2 2 4-4"/>', 2),
  usage: stroke('<path d="M12 2a10 10 0 1 0 10 10H12zM16 2.5V8h5.5A9 9 0 0 0 16 2.5Z"/>'),
  providers: stroke('<path d="M4 6h6m4 0h6M4 12h10m4 0h2M4 18h2m4 0h10M10 4v4m8 2v4M6 16v4"/>'),
  warning: stroke('<path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/>'),
  plus: stroke('<path d="M12 5v14M5 12h14"/>'),
  schedule: stroke('<path d="M4 8a9 9 0 1 1 0 8M4 3v5h5m3-1v5l3 2"/>'),
  time: stroke('<path d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 6v6l4 2"/>'),
  play: stroke('<path d="M6 4v16l14-8z"/>'),
  trash: stroke('<path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7"/>'),
  signal: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M14.5 3.65A8.6 8.6 0 1 0 20.4 11" stroke="currentColor" stroke-linecap="round" stroke-width="2.3"/><circle cx="18.6" cy="6.24" r="2.4" fill="currentColor"/></svg>`,
  bot: stroke('<path d="M5 7h14q2 0 2 2v9q0 2-2 2H5q-2 0-2-2V9q0-2 2-2ZM12 7V3H9M8 12v3m8-3v3M1 12v4m22-4v4"/>'),
  phone: stroke('<rect x="5" y="2" width="14" height="20" rx="3"/><path d="M11 18h2"/>'),
  monitor: stroke('<path d="M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2ZM12 17v4m-4 0h8"/>'),
  pencil: stroke('<path d="m4 16-1 5 5-1L21 7l-4-4ZM14 6l4 4"/>'),
  qr: stroke('<path d="M3 3h6v6H3zM15 3h6v6h-6zM3 15h6v6H3zM15 15v3h3v3m3-6v1m-7 5h.2m6.8 0h.1"/>'),
  copy: stroke('<path d="M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM15 4q0-2-2-2H5Q3 2 3 4v10q0 2 2 2"/>'),
  lock: stroke('<path d="M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2ZM7 10V7a5 5 0 0 1 10 0v3m-5 4v3"/>'),
  sessions: stroke('<path d="M4 18V6a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3H9l-5 3zM8 8h9m-9 5h5"/>'),
  queue: stroke('<path d="M3 6h12"/><path d="M3 12h9"/><path d="M3 18h12"/><path d="M18 9v6"/><path d="M15 12h6"/>', 2),
  steer: stroke('<polyline points="15 14 20 9 15 4"/><path d="M4 20v-7a4 4 0 0 1 4-4h12"/>', 2),
};
