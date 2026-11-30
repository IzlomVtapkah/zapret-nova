type Props = {
  name: string;
  size?: number;
  className?: string;
};

const paths: Record<string, string> = {
  power: "M12 3v9M7.5 6.3a8 8 0 1 0 9 0",
  bolt: "M13 2 4.5 13.5H11l-1 8.5 8.5-11.5H12l1-8.5Z",
  layers: "M12 3 3 7.5l9 4.5 9-4.5L12 3ZM3 12.5l9 4.5 9-4.5M3 17l9 4.5 9-4.5",
  wand: "M15 4V2m0 20v-2m5-8h2M2 12h2m13.5-6.5 1.5-1.5M4 20l10-10 2 2L6 22l-2-2ZM15.5 8.5l1.5-1.5",
  stethoscope:
    "M6 3v6a4 4 0 0 0 8 0V3M4 3h4M12 3h4M10 17v-2a4 4 0 0 0-4-4M6 12a2 2 0 1 0 0-.01M18 8v6a3 3 0 0 0 3 3",
  terminal: "M4 5h16v14H4zM8 10l2.5 2L8 14m5 0h3",
  settings:
    "M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7ZM19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-2.9 1.2 2 2 0 1 1-4 0 1.7 1.7 0 0 0-2.9-1.2l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1A1.7 1.7 0 0 0 3 15a2 2 0 1 1 0-4 1.7 1.7 0 0 0 1.2-2.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1A1.7 1.7 0 0 0 9 4.2a2 2 0 1 1 4 0 1.7 1.7 0 0 0 2.9 1.2l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0 1.2 2.9 2 2 0 1 1 0 4 1.7 1.7 0 0 0-1.6 1Z",
  download: "M12 3v12m0 0 4.5-4.5M12 15 7.5 10.5M4 20h16",
  refresh: "M21 12a9 9 0 1 1-3-6.7M21 4v5h-5",
  search: "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16ZM21 21l-4.3-4.3",
  check: "m4 12.5 5 5L20 6.5",
  alert: "M12 8v5m0 3.5v.5M10.3 3.6 2.5 17a2 2 0 0 0 1.7 3h15.6a2 2 0 0 0 1.7-3L13.7 3.6a2 2 0 0 0-3.4 0Z",
  info: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM12 11v6m0-9v.5",
  x: "M6 6l12 12M18 6 6 18",
  copy: "M9 9h10v12H9zM5 15V3h10",
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
  play: "M8 5.5v13l11-6.5-11-6.5Z",
  stop: "M7 7h10v10H7z",
  globe: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM3 12h18M12 3c2.5 2.4 3.8 5.6 3.8 9S14.5 18.6 12 21c-2.5-2.4-3.8-5.6-3.8-9S9.5 5.4 12 3Z",
  trash: "M4 7h16M9 7V4h6v3m-8 0 1 14h8l1-14",
  clock: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM12 7v5l3.5 2",
  shield: "M12 3 5 6v6c0 4.2 2.9 7.7 7 9 4.1-1.3 7-4.8 7-9V6l-7-3Z",
  send: "M22 2 11 13M22 2l-7 20-4-9-9-4 20-7Z",
  activity: "M3 12h4l3 8 4-16 3 8h4",
  minimize: "M5 12h14",
  maximize: "M8 3H5a2 2 0 0 0-2 2v3M16 3h3a2 2 0 0 1 2 2v3M8 21H5a2 2 0 0 1-2-2v-3M16 21h3a2 2 0 0 0 2-2v-3",
  history: "M3 12a9 9 0 1 0 3-6.7M3 4v5h5M12 7v5l3.5 2",
  "arrow-left": "M19 12H5m0 0 6-6m-6 6 6 6",
};

export function Icon({ name, size = 18, className }: Props) {
  const d = paths[name] ?? paths.info;
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={d} />
    </svg>
  );
}