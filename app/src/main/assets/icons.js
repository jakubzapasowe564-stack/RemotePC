"use strict";

const paths = {
  monitor: "M3 4h18v13H3z M9 21h6m-3-4v4",
  home: "M3 11l9-8 9 8v9h-6v-6H9v6H3z",
  tasks: "M3 5h18v15H3z M3 9h18m-14 5h3m-3 3h7",
  pad: "M3 5h18v14H3z M3 14h18m-9 0v5",
  files: "M3 6h7l2 3h9v11H3z",
  clip: "M9 5H5v16h14V5h-4 M9 3h6v4H9z",
  arrow: "M4 12h15m-6-6 6 6-6 6",
  up: "M6 17 18 5m-10 0h10v10",
  back: "m14 5-7 7 7 7",
  dots: "M5 12h.01m7 0h.01m7 0h.01",
  shutdown: "M12 2v9 M7 5a8 8 0 1 0 10 0",
  sleep: "M20 14A9 9 0 0 1 10 3a9 9 0 1 0 10 11z",
  restart: "M20 9a8 8 0 1 0 0 7 M20 3v6h-6",
  expand: "M8 3H3v5m13-5h5v5M3 16v5h5m8 0h5v-5",
  bell: "M5 17h14l-2-3V9a5 5 0 0 0-10 0v5z M10 20a2 2 0 0 0 4 0",
  check: "m4 12 5 5 11-11",
  x: "m6 6 12 12M18 6 6 18",
  plus: "M12 4v16M4 12h16",
  keyboard: "M2 5h20v14H2z M6 9h1m3 0h1m3 0h1m3 0h1M6 12h1m3 0h1m3 0h1m3 0h1m-13 3h10",
  mouse: "M7 10a5 5 0 0 1 10 0v6a5 5 0 0 1-10 0z M12 7v4",
  cursor: "M5 3l14 9-7 1-3 7z",
  phone: "M7 2h10v20H7z M11 18h2",
  copy: "M8 7h12v14H8z M5 17H3V3h12v2",
  swap: "M3 7h16l-4-4m6 14H5l4 4",
  document: "M5 2h9l5 5v15H5z M14 2v6h5",
  download: "M12 3v12m-5-5 5 5 5-5M4 17v4h16v-4",
  upload: "M12 16V4m-5 5 5-5 5 5M4 17v4h16v-4",
  more: "m9 5 7 7-7 7",
  signal: "M3 18h2v3H3z M10 13h2v8h-2z M17 6h2v15h-2z",
  wrench: "M4 5h16M4 12h16M4 19h16 M8 3v4m9 3v4M9 17v4",
  globe: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M3 12h18 M12 3q-8 9 0 18 8-9 0-18",
  terminal: "M2 4h20v16H2z M5 8l4 4-4 4m7 0h5",
  music: "M9 17V6l10-2v11 M9 16c-6-2-7 5-2 4q2 0 2-3m10-3c-6-2-7 5-2 4q2 0 2-3",
  link: "M8 15l7-7m-6 5-1 1a3 3 0 1 1-4-4l4-4a3 3 0 0 1 5 0m-2 12a3 3 0 0 0 5 0l4-4a3 3 0 0 0-4-4",
  lock: "M4 10h16v11H4z M8 10V7a4 4 0 0 1 8 0v3",
  clock: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M12 6v6l4 2"
};

function icon(key, size = 22) {
  return '<svg aria-hidden="true" width="' + size + '" height="' + size + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="' + (key === "dots" ? 3.4 : 1.55) + '" stroke-linecap="round" stroke-linejoin="round"><path d="' + paths[key] + '"/></svg>';
}

function brand() {
  return '<span class="brandmark">' + '<svg viewBox="0 0 32 32" width="32" height="32" fill="none" aria-hidden="true"><path d="M3 8h14l-4 5H3zM3 17h8l-4 5H3zM19 8h10L17 24H8z" fill="currentColor"/></svg>' + '</span><span class="brandname">Remote<span>PC</span></span>';
}
