import type { SVGProps } from "react";

const base: SVGProps<SVGSVGElement> = {
  width: 20,
  height: 20,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round",
  strokeLinejoin: "round",
  "aria-hidden": true,
  focusable: false,
};

export const HandIcon = () => (
  <svg {...base}>
    <path d="M8 13V5.5a1.5 1.5 0 0 1 3 0V11m0-1V4.5a1.5 1.5 0 0 1 3 0V11m0-4.5a1.5 1.5 0 0 1 3 0V13m0-4.5a1.5 1.5 0 0 1 3 0V15a6 6 0 0 1-6 6h-1.5a6 6 0 0 1-4.7-2.3L4 14.5a1.5 1.5 0 0 1 2.3-1.9L8 15" />
  </svg>
);

export const ZoomIcon = () => (
  <svg {...base}>
    <circle cx="10.5" cy="10.5" r="6.5" />
    <path d="m20 20-4.9-4.9M10.5 8v5M8 10.5h5" />
  </svg>
);

export const PlusIcon = () => (
  <svg {...base} width={16} height={16}>
    <path d="M12 5v14M5 12h14" />
  </svg>
);

export const CloseIcon = () => (
  <svg {...base} width={14} height={14}>
    <path d="m6 6 12 12M18 6 6 18" />
  </svg>
);

export const RectSelectIcon = () => (
  <svg {...base}>
    <rect x="4" y="5" width="16" height="14" strokeDasharray="3 2.5" />
  </svg>
);

export const EllipseSelectIcon = () => (
  <svg {...base}>
    <ellipse cx="12" cy="12" rx="8" ry="6" strokeDasharray="3 2.5" />
  </svg>
);

export const LassoIcon = () => (
  <svg {...base}>
    <path d="M5 11c0-3.5 3.6-6 8-6s7 2.2 7 5-3.2 4.6-7.5 4.6c-1.2 0-2.1-.2-2.9-.5M9 14.2c-1.4 1.8-1 4.3 1.5 4.8" strokeDasharray="3 2.5" />
  </svg>
);

export const PolygonLassoIcon = () => (
  <svg {...base}>
    <path d="m4 15 4-9 6 3 6-3-2 12-8 1z" strokeDasharray="3 2.5" />
  </svg>
);

export const WandIcon = () => (
  <svg {...base}>
    <path d="m5 19 9-9M14 10l-1.5-3.5L16 8l3.5-1.5L18 10l1.5 3.5L16 12l-3.5 1.5z" />
    <path d="M6 5v3M4.5 6.5h3" />
  </svg>
);

/** Pictogramme textuel : pour les outils qui n'ont pas encore de dessin dédié. */
export const Glyph = ({ children }: { children: string }) => (
  <span aria-hidden="true" style={{ fontSize: 18, lineHeight: 1 }}>{children}</span>
);

// Icônes d'outils : même grille 24×24, même trait, pour que la barre d'outils soit homogène.
export const BrushIcon = () => (
  <svg {...base}>
    <path d="M20.3 3.7a1.6 1.6 0 0 0-2.3 0L10 11.7l2.3 2.3 8-8a1.6 1.6 0 0 0 0-2.3Z" />
    <path d="M9.5 12.5C7 12.5 5.5 14 5.5 16.2c0 1.2-.7 2.2-1.5 2.8 3.5 1 7.5-.2 7.5-3.3" />
  </svg>
);
export const PencilIcon = () => (
  <svg {...base}>
    <path d="M4 20l1-4L16.5 4.5a2.1 2.1 0 0 1 3 3L8 19l-4 1Z" />
    <path d="m14.5 6.5 3 3" />
  </svg>
);
export const EraserIcon = () => (
  <svg {...base}>
    <path d="M7 20h11" />
    <path d="m5.2 14.8 8.1-8.1a2 2 0 0 1 2.8 0l2.2 2.2a2 2 0 0 1 0 2.8L11.5 18H8.6l-3.4-3.4a1 1 0 0 1 0-1.4Z" />
    <path d="m9.5 10.5 5 5" />
  </svg>
);
export const BucketIcon = () => (
  <svg {...base}>
    <path d="M5 11.2 11.6 4.6a1.5 1.5 0 0 1 2.1 0l4.7 4.7a1.5 1.5 0 0 1 0 2.1L12.8 17a1.5 1.5 0 0 1-2.1 0L5 11.2Z" />
    <path d="M5.5 11.5h12.8" />
    <path d="M20.2 14.6c1 1.4 1.5 2.3 1.5 3a1.5 1.5 0 0 1-3 0c0-.7.5-1.6 1.5-3Z" />
  </svg>
);
export const GradientIcon = () => (
  <svg {...base}>
    <rect x="3.5" y="3.5" width="17" height="17" rx="2.5" />
    <path d="M8 3.5v17" opacity=".9" />
    <path d="M12 3.5v17" opacity=".6" />
    <path d="M16 3.5v17" opacity=".3" />
  </svg>
);
export const CloneIcon = () => (
  <svg {...base}>
    <path d="M12 3a3 3 0 0 1 3 3c0 1.6-1 2.3-1.5 3.4-.2.6.1 1.1.8 1.1H17a3 3 0 0 1 3 3v1.5H4V13.5a3 3 0 0 1 3-3h1.7c.7 0 1-.5.8-1.1C9 8.3 9 7.6 9 6a3 3 0 0 1 3-3Z" />
    <path d="M5 18h14v3H5z" />
  </svg>
);
export const HealIcon = () => (
  <svg {...base}>
    <rect x="3" y="9" width="18" height="6" rx="3" transform="rotate(-45 12 12)" />
    <path d="M10.6 10.6h.01M13.4 13.4h.01M10.6 13.4h.01M13.4 10.6h.01" strokeWidth={2.4} />
  </svg>
);
export const SpotHealIcon = () => (
  <svg {...base}>
    <circle cx="12" cy="12" r="8" strokeDasharray="2.6 3" />
    <path d="M12 8.5v7M8.5 12h7" />
  </svg>
);
export const PatchIcon = () => (
  <svg {...base}>
    <rect x="4" y="4" width="16" height="16" rx="2.5" strokeDasharray="3 3" />
    <path d="m9 15 6-6M10.5 9H15v4.5" />
  </svg>
);
export const BlurIcon = () => (
  <svg {...base}>
    <path d="M12 3.5c3.5 4 6 7 6 10a6 6 0 0 1-12 0c0-3 2.5-6 6-10Z" />
  </svg>
);
export const SharpenIcon = () => (
  <svg {...base}>
    <path d="m12 4 8.5 15h-17L12 4Z" />
    <path d="M12 10v4" />
  </svg>
);
export const SmudgeIcon = () => (
  <svg {...base}>
    <path d="M3.5 15.5c2.5-6 5 4 8-1.5s5.5-3.5 9-1" />
    <path d="M3.5 19.500c2.5-3 5 1 8-1.500s5-1.5 9 0" opacity=".55" />
  </svg>
);
export const DodgeIcon = () => (
  <svg {...base}>
    <circle cx="12" cy="12" r="3.8" />
    <path d="M12 3v2.200M12 18.800V21M3 12h2.200M18.8 12H21M5.6 5.600l1.5 1.500M16.9 16.900l1.5 1.500M5.6 18.400l1.5-1.500M16.9 7.100l1.5-1.5" />
  </svg>
);
export const BurnIcon = () => (
  <svg {...base}>
    <path d="M20 14.500A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.500Z" />
  </svg>
);
export const SpongeIcon = () => (
  <svg {...base}>
    <rect x="3.5" y="8" width="17" height="10" rx="3.5" />
    <path d="M8 12h.01M12 14h.01M16 12h.01M10.5 16h.01M14.5 10.500h.01" strokeWidth={2.4} />
  </svg>
);
export const LiquifyIcon = () => (
  <svg {...base}>
    <path d="M3 8.500c3-3 6 3 9 0s6 3 9 0" />
    <path d="M3 15.500c3-3 6 3 9 0s6 3 9 0" />
  </svg>
);
export const TextIcon = () => (
  <svg {...base}>
    <path d="M5 7V4.500h14V7M12 4.500v15M9 19.500h6" />
  </svg>
);
export const PenIcon = () => (
  <svg {...base}>
    <path d="m12 2.5 5.5 9.5-3.2 2.400H9.700L6.5 12 12 2.500Z" />
    <path d="M12 14.400V21" />
    <circle cx="12" cy="10.5" r="1.1" />
  </svg>
);
export const RectIcon = () => (
  <svg {...base}>
    <rect x="4" y="6" width="16" height="12" rx=".8" />
  </svg>
);
export const RoundedRectIcon = () => (
  <svg {...base}>
    <rect x="4" y="6" width="16" height="12" rx="4" />
  </svg>
);
export const EllipseIcon = () => (
  <svg {...base}>
    <ellipse cx="12" cy="12" rx="9" ry="6.5" />
  </svg>
);
export const LineIcon = () => (
  <svg {...base}>
    <path d="M5 19 19 5" />
    <circle cx="5" cy="19" r="1.2" />
    <circle cx="19" cy="5" r="1.2" />
  </svg>
);
export const DirectSelectIcon = () => (
  <svg {...base}>
    <path d="M5 3.5 18 12l-5.6 1.4L9.5 19 5 3.5Z" fill="currentColor" fillOpacity=".15" />
    <rect x="15.5" y="15.5" width="5" height="5" rx=".6" />
  </svg>
);
export const ArtboardIcon = () => (
  <svg {...base}>
    <rect x="6" y="6" width="12" height="12" rx="1" />
    <path d="M6 2.5v2M18 2.5v2M6 19.5v2M18 19.5v2M2.5 6h2M2.5 18h2M19.5 6h2M19.5 18h2" />
  </svg>
);

/** Dessins d'un seul trait, par nom. Même grille et même épaisseur que les icônes ci-dessus. */
const PATHS = {
  move: "M12 3v18M3 12h18M12 3 9.5 5.5M12 3l2.5 2.5M12 21l-2.5-2.5M12 21l2.5-2.5M3 12l2.5-2.5M3 12l2.5 2.5M21 12l-2.5-2.5M21 12l-2.5 2.5",
  crop: "M7 2.5V17h14.5M2.5 7H17v14.5",
  eyedropper: "m13.5 6.5 4 4M12 5l7 7M15 8l2.4-2.4a2 2 0 0 1 2.9 0 2 2 0 0 1 0 2.9L18 11M14 9.5l-8 8L4 20l2.5-2 8-8",
  undo: "M8.5 5 4 9.5 8.5 14M4 9.5h10a5.5 5.5 0 0 1 0 11h-3.5",
  redo: "M15.500 5 20 9.500 15.500 14M20 9.500H10a5.500 5.500 0 0 0 0 11h3.500",
  compare: "M12 3v18M10 6H4.500v12H10M14 6h5.500v12H14",
  fit: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
  minus: "M5 12h14",
  plus: "M12 5v14M5 12h14",
  image: "M4 5h16v14H4zM4 16l4.500-4.500 4 4L15 13l5 5M15.500 9.200v.1",
  layer: "M12 4 3.500 8.500 12 13l8.500-4.500zM3.500 13 12 17.500 20.500 13",
  duplicate: "M8 8h12v12H8zM16 8V4H4v12h4",
  trash: "M4.500 7h15M9 7V4h6v3M6.500 7l1 13h9l1-13M10 11v5M14 11v5",
  eye: "M2.500 12S6 5.500 12 5.500 21.500 12 21.500 12 18 18.500 12 18.500 2.500 12 2.500 12zM12 9.200a2.800 2.800 0 1 0 0 5.600 2.800 2.800 0 0 0 0-5.600",
  eyeOff: "M4 4l16 16M9.500 5.900A9 9 0 0 1 12 5.500c6 0 9.500 6.500 9.500 6.500a17 17 0 0 1-3 3.700M6 7.700A16 16 0 0 0 2.500 12S6 18.500 12 18.500a9 9 0 0 0 4-.9",
  lock: "M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 0 1 7 0v3",
  retouch: "M4 7h9M17 7h3M4 17h3M11 17h9M15 4.800a2.200 2.200 0 1 0 0 4.400 2.200 2.200 0 0 0 0-4.400M9 14.800a2.200 2.200 0 1 0 0 4.400 2.200 2.200 0 0 0 0-4.400",
  cutout: "M6.500 3.800a2.700 2.700 0 1 0 0 5.400 2.700 2.700 0 0 0 0-5.400M6.500 14.800a2.700 2.700 0 1 0 0 5.400 2.700 2.700 0 0 0 0-5.400M8.800 8 20 17.500M8.800 16 20 6.500",
  paint: "M20 4c-5 1.500-9 5.500-10.500 9.500l2 2C15.500 14 19 9.500 20 4zM9 14.500c-2.500-.3-3.800 1.200-4 3-.1 1.200-.8 1.800-2 2 3 1.200 7.500.5 8-3z",
  text: "M5 7V4.500h14V7M12 4.500v15M9 19.500h6",
  export: "M12 15V3.500M7.500 8 12 3.500 16.500 8M4 14v6h16v-6",
  wand: "m4 20 11-11M13 7l4 4M17 3v3M21 7h-3M20 4l-1.500 1.500M9 4v2M5 8h2",
  heal: "m8 3.500 12.500 12.500-4.500 4.500L3.500 8zM10 10v.1M14 14v.1M10 14v.1M14 10v.1",
  hide: "M4 20h16M7 16l-3-3 8.500-8.500 6 6L13 16zM9 8l6 6",
  reveal: "M5 19c4.500 0 3-5.500 7-5.500M12 13.500 19 4l2 2-7 9.500zM4 6h6M7 3v6",
  rotateLeft: "M4 5v5h5M4.500 10a8 8 0 1 1-.3 4.500",
  rotateRight: "M20 5v5h-5M19.500 10a8 8 0 1 0 .3 4.500",
  flipH: "M12 3v18M9 7 3.500 17H9zM15 7l5.500 10H15z",
  flipV: "M3 12h18M7 9 17 3.500V9zM7 15l10 5.500V15z",
  alignLeft: "M4 3v18M7.500 6h12v4.500h-12zM7.500 13.500h7V18h-7z",
  alignCenterX: "M12 3v3M12 10.500v3M12 18v3M5 6h14v4.500H5zM8 13.500h8V18H8z",
  alignRight: "M20 3v18M4.500 6h12v4.500h-12zM9.500 13.500h7V18h-7z",
  alignTop: "M3 4h18M6 7.500v12h4.500v-12zM13.500 7.500v7H18v-7z",
  alignCenterY: "M3 12h3M10.500 12h3M18 12h3M6 5v14h4.500V5zM13.500 8v8H18V8z",
  alignBottom: "M3 20h18M6 4.500v12h4.500v-12zM13.500 9.500v7H18v-7z",
  fill: "M3.500 5h17v14h-17zM7 12h10M7 12l2-2M7 12l2 2M17 12l-2-2M17 12l-2 2",
  contain: "M3.500 5h17v14h-17zM7.500 8.500h9v7h-9z",
  more: "M5.500 12v.1M12 12v.1M18.500 12v.1",
  chevron: "m8 10 4 4 4-4",
  folder: "M3.500 6h6l2 2.500h9V19h-17z",
  open: "M3.500 19V6h6l2 2.500h7V11M3.500 19l3-8h15l-3 8z",
  bold: "M7 4.500h6a3.700 3.700 0 0 1 0 7.500H7zM7 12h7a3.800 3.800 0 0 1 0 7.500H7z",
  italic: "M10 4.500h7M7 19.500h7M14 4.500l-4 15",
  textLeft: "M4 6h16M4 12h10M4 18h13",
  textCenter: "M4 6h16M7 12h10M5.500 18h13",
  textRight: "M4 6h16M10 12h10M7 18h13",
  textJustify: "M4 6h16M4 12h16M4 18h16",
  swap: "M4 8h14l-3.500-3.500M20 16H6l3.500 3.500",
  merge: "M12 3v10M8 9.500l4 4 4-4M4 20h16M4 16.500h16",
  transparent: "M4 4h16v16H4zM4 12h16M12 4v16",
  invert: "M12 4a8 8 0 1 0 0 16zM12 4a8 8 0 0 1 0 16",
  check: "m5 12.500 4.500 4.500L19 7",
  mask: "M4 5h16v14H4zM12 8.500a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7",
  clip: "M7 4v9h11M14.500 9.500 18 13l-3.500 3.500M4 20h16",
  copy: "M8 8h12v12H8zM16 8V4H4v12h4",
  paste: "M8 5H5v15h14V5h-3M8 3.500h8v3.500H8zM8.500 12h7M8.500 15.500h5",
} as const;

export type IconName = keyof typeof PATHS;

export const Icon = ({ name, size = 20 }: { name: IconName; size?: number }) => (
  <svg {...base} width={size} height={size}>
    <path d={PATHS[name]} />
  </svg>
);
