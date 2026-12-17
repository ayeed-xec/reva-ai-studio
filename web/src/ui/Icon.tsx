const iconPaths = {
  home: 'M3 10.5 12 3l9 7.5V21h-6v-6H9v6H3z',
  menu: 'M4 6h16M4 12h16M4 18h16',
  close: 'M6 6l12 12M18 6 6 18',
  chat: 'M4 5h16v11H9l-5 4z',
  model: 'M12 3 4 7.5v9L12 21l8-4.5v-9zM4 7.5 12 12l8-4.5M12 12v9',
  gpu: 'M5 7h14v10H5zM9 7V4M15 7V4M9 20v-3M15 20v-3M9 11h6v2H9z',
  slices: 'M4 5h16v14H4zM8 5v14M12 5v14M16 5v14',
  person: 'M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8M5 21v-1a7 7 0 0 1 14 0v1',
  users: 'M15 20v-2a3 3 0 0 0-6 0v2M12 12a3 3 0 1 0 0-6 3 3 0 0 0 0 6M20 20v-2a3 3 0 0 0-2-2.8M16 6.2a3 3 0 0 1 0 5.6',
  collapse: 'M11 17l-5-5 5-5M18 17l-5-5 5-5',
  releases: 'M5 21V4h9l1 3h4v9h-6l-1-3H5',
  settings: 'M4 7h10M18 7h2M4 17h4M12 17h8M14 5v4M8 15v4',
  audit: 'M8 4h8v3H8zM6 5H5v16h14V5h-1M9 12h6M9 16h4',
  bell: 'M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 20a2 2 0 0 0 4 0',
  calendar: 'M4 6h16v15H4zM4 10h16M8 3v5M16 3v5',
  timetable: 'M4 6h16v15H4zM4 10h16M8 3v5M16 3v5M8 14h3M13 14h3M8 17h3',
  week: 'M3 5h18v15H3zM3 9h18M7 9v11M11 9v11M15 9v11M19 9v11',
  key: 'M8 15a4 4 0 1 1 3.9-5H21v3h-2v2h-3v-2h-4.1A4 4 0 0 1 8 15z',
  dataset: 'M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3zM4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3',
  usage: 'M4 20h16M6 16v-5M11 16V6M16 16v-8',
  budget: 'M12 21a9 9 0 1 1 9-9M12 12l4-4M12 3v2M3 12h2M17.5 17.5l3 3M15 21h6',
  flask: 'M9 3h6M10 3v6l-5 9a2 2 0 0 0 1.7 3h10.6a2 2 0 0 0 1.7-3l-5-9V3M7.5 14h9',
  grade: 'M4 4h16v16H4zM8 12l3 3 5-6',
  notebook: 'M6 3h12v18H6zM9 3v18M12 8h4M12 12h4',
  notebooks: 'M8 3h12v14H8zM4 7v14h12M11 3v14',
  classes: 'M3 8l9-4 9 4-9 4zM7 10v5c0 1.7 2.2 3 5 3s5-1.3 5-3v-5M21 8v6',
  library: 'M4 4h4v16H4zM10 4h4v16h-4zM16 5l3.5-1 2.5 15-3.5 1z',
  build: 'M14.5 6.5a4 4 0 0 0 5 5L12 19l-3 1 1-3 7.5-7.5zM3 21h6',
  review: 'M4 20h4L19 9l-4-4L4 16zM13 7l4 4',
  pie: 'M12 3v9h9a9 9 0 1 1-9-9zM15 3.5A9 9 0 0 1 20.5 9H15z',
  thumb: 'M7 11v10H3V11zM7 11l4-8a2 2 0 0 1 2 2v4h6a2 2 0 0 1 2 2.3l-1.4 7A2 2 0 0 1 17.6 20H7',
  shelf: 'M3 20h18M5 20V8h3v12M10 20V5h3v15M15 20l1-11 3 .5-1 10.5',
  jobs: 'M4 6h16M4 12h16M4 18h10M18 16v4M16 18h4',
  tune: 'M12 3l1.8 4.2L18 9l-4.2 1.8L12 15l-1.8-4.2L6 9l4.2-1.8zM18 15l.9 2.1L21 18l-2.1.9L18 21l-.9-2.1L15 18l2.1-.9z',
  clock: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2',
  play: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM10 8.5v7l6-3.5z',
  models: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
  inbox: 'M3 13l3-8h12l3 8v6H3zM3 13h5l1.5 3h5L16 13h5',
  group: 'M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6M3 20v-1a5 5 0 0 1 10 0v1M16 11a2.5 2.5 0 1 0 0-5M17 14a4 4 0 0 1 4 4v2',
  shield: 'M12 3l8 3v6c0 4.5-3.4 8-8 9-4.6-1-8-4.5-8-9V6zM9 12l2 2 4-4',
  pulse: 'M3 12h4l2-5 4 10 2-5h6',
  live: 'M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.6 5.6a9 9 0 0 0 0 12.8M18.4 5.6a9 9 0 0 1 0 12.8',
  queue: 'M4 5h10M4 10h10M4 15h6M17 8v12M14 17l3 3 3-3',
  toggle: 'M3 12a5 5 0 0 1 5-5h8a5 5 0 0 1 0 10H8a5 5 0 0 1-5-5zM16 14.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5',
  gauge: 'M4 18a8 8 0 1 1 16 0M12 18l4-6M8 14h.01M12 10h.01',
  tokens: 'M7 8a4 4 0 1 0 0 .01M17 16a4 4 0 1 0 0 .01M10 10l4 4',
  server: 'M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01',
  trend: 'M3 20h18M4 15l5-5 4 3 7-7M15 6h5v5',
  message: 'M4 5h16v12H8l-4 3zM8 9h8M8 13h5',
  send: 'M21 3L10 14M21 3l-7 18-4-7-7-4z',
  storage: 'M3 14l3-9h12l3 9v5H3zM3 14h18M7 17h.01M11 17h.01',
  puzzle: 'M10 4a2 2 0 1 1 4 0v2h4v4h-2a2 2 0 1 0 0 4h2v4h-4v-2a2 2 0 1 0-4 0v2H6v-4h2a2 2 0 1 0 0-4H6V6h4z',
  apps: 'M5 5h4v4H5zM15 5h4v4h-4zM5 15h4v4H5zM15 15h4v4h-4z',
  plug: 'M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4',
  signin: 'M10 4h9v16h-9M3 12h11M10 8l4 4-4 4',
  grid: 'M3 3h18v18H3zM3 9h18M3 15h18M9 3v18M15 3v18',
  report: 'M6 3h9l3 3v15H6zM9 7h4M9 11h6M9 15h6',
  mail: 'M3 6h18v12H3zM3 6l9 7 9-7',
  bars: 'M3 20h18M6 17v-6M10 17V7M14 17v-9M18 17V4',
  backup: 'M3 5h18v4H3zM5 9v10h14V9M10 13h4',
  keyList: 'M7 13a3.5 3.5 0 1 1 3.4-4.5H19v3h-2v2h-2.5v-2h-4.1A3.5 3.5 0 0 1 7 13zM5 18h14M5 21h9',
  keyRules: 'M7 12a3.5 3.5 0 1 1 3.4-4.5H19v3h-2v2h-2.5v-2h-4.1A3.5 3.5 0 0 1 7 12zM4 19h9M17 19h3M15 17v4',
} as const;

export type IconName = keyof typeof iconPaths;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width="16"
      height="16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      className="shrink-0"
    >
      <path d={iconPaths[name]} />
    </svg>
  );
}
