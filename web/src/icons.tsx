import type { ReactNode } from 'react';

const icons = {
  upload: <><path d="M12 15V4m-4 4 4-4 4 4M4 16v4h16v-4"/></>,
  image: <><rect x="3" y="4" width="18" height="16" rx="3"/><path d="m4 17 5-5 4 3 3-4 4 4"/><circle cx="9" cy="9" r="1"/></>,
  globe: <><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c5 5 5 13 0 18m0-18c-5 5-5 13 0 18"/></>,
  download: <path d="M12 4v12m-4-4 4 4 4-4M4 17v3h16v-3"/>,
  arrow: <path d="M4 12h16m-6-6 6 6-6 6"/>,
  sliders: <><path d="M4 7h16M4 17h16"/><circle cx="8" cy="7" r="2" fill="white"/><circle cx="15" cy="17" r="2" fill="white"/></>,
  refresh: <path d="M20 6v6h-6m6 0a8 8 0 1 0-2 6"/>,
  close: <path d="m6 6 12 12M6 18 18 6"/>,
  check: <path d="m5 12 4 4L19 6"/>,
} satisfies Record<string, ReactNode>;

export function Icon({ name }: { name: keyof typeof icons }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7"
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{icons[name]}</svg>;
}
