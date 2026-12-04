const iconPaths = {
  home: 'M3 10.5 12 3l9 7.5V21h-6v-6H9v6H3z',
  menu: 'M4 6h16M4 12h16M4 18h16',
  close: 'M6 6l12 12M18 6 6 18',
  chat: 'M4 5h16v11H9l-5 4z',
  model: 'M12 3 4 7.5v9L12 21l8-4.5v-9zM4 7.5 12 12l8-4.5M12 12v9',
  gpu: 'M5 7h14v10H5zM9 7V4M15 7V4M9 20v-3M15 20v-3M9 11h6v2H9z',
  users: 'M15 20v-2a3 3 0 0 0-6 0v2M12 12a3 3 0 1 0 0-6 3 3 0 0 0 0 6M20 20v-2a3 3 0 0 0-2-2.8M16 6.2a3 3 0 0 1 0 5.6',
  collapse: 'M11 17l-5-5 5-5M18 17l-5-5 5-5',
  releases: 'M5 21V4h9l1 3h4v9h-6l-1-3H5',
  settings: 'M4 7h10M18 7h2M4 17h4M12 17h8M14 5v4M8 15v4',
  audit: 'M8 4h8v3H8zM6 5H5v16h14V5h-1M9 12h6M9 16h4',
  bell: 'M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 20a2 2 0 0 0 4 0',
  calendar: 'M4 6h16v15H4zM4 10h16M8 3v5M16 3v5',
  key: 'M8 15a4 4 0 1 1 3.9-5H21v3h-2v2h-3v-2h-4.1A4 4 0 0 1 8 15z',
  dataset: 'M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3zM4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3',
  usage: 'M4 20h16M6 16v-5M11 16V6M16 16v-8',
  budget: 'M12 21a9 9 0 1 1 9-9M12 12l4-4M12 3v2M3 12h2M17.5 17.5l3 3M15 21h6',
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
