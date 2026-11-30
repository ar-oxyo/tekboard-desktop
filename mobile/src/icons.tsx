// A few line icons (24 grid, 1.75 stroke), drawn here so the page loads nothing else.
import type { JSX } from "preact";

const I = (d: JSX.Element) => () => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    {d}
  </svg>
);

export const Sun = I(
  <>
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2.5v2M12 19.5v2M4.6 4.6l1.4 1.4M18 18l1.4 1.4M2.5 12h2M19.5 12h2M4.6 19.4L6 18M18 6l1.4-1.4" />
  </>,
);
export const Calendar = I(
  <>
    <rect x="3.5" y="5" width="17" height="15.5" rx="2" />
    <path d="M3.5 9.5h17M8 3v4M16 3v4" />
  </>,
);
export const Folder = I(<path d="M3.5 7a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" />);
export const Checks = I(
  <>
    <path d="M4 7l2 2 3.5-3.5M4 15l2 2 3.5-3.5" />
    <path d="M13 7.5h7M13 15.5h7" />
  </>,
);
export const Users = I(
  <>
    <circle cx="9" cy="8.5" r="3.5" />
    <path d="M2.5 20c.6-3.4 3.2-5.5 6.5-5.5s5.9 2.1 6.5 5.5" />
    <path d="M16 5.2a3.3 3.3 0 0 1 0 6.6M18.5 14.8c1.7.8 2.8 2.6 3 5.2" />
  </>,
);
export const Refresh = I(
  <>
    <path d="M20 11a8 8 0 0 0-14.5-4.5L4 8" />
    <path d="M4 3.5V8h4.5" />
    <path d="M4 13a8 8 0 0 0 14.5 4.5L20 16" />
    <path d="M20 20.5V16h-4.5" />
  </>,
);
export const Gear = I(
  <>
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
  </>,
);
export const Left = I(<path d="M15 5l-7 7 7 7" />);
export const Right = I(<path d="M9 5l7 7-7 7" />);
export const Lock = I(
  <>
    <rect x="4.5" y="10.5" width="15" height="10" rx="2" />
    <path d="M8 10.5V7.5a4 4 0 0 1 8 0v3" />
  </>,
);

/** The TekBoard mark: a T in a progress ring, two inks. */
export function Mark({ class: cls }: { class?: string }) {
  return (
    <svg class={cls} viewBox="0 0 48 48" aria-hidden="true">
      <circle cx="24" cy="24" r="16" fill="none" stroke="var(--line-strong)" stroke-width="4.5" />
      <circle cx="24" cy="24" r="16" fill="none" stroke="var(--accent)" stroke-width="4.5" stroke-linecap="round" stroke-dasharray="74 27" transform="rotate(-90 24 24)" />
      <path d="M17.5 18.5h13M24 18.5v12" fill="none" stroke="var(--fg)" stroke-width="5" stroke-linecap="round" />
    </svg>
  );
}

export const Pin = I(
  <>
    <path d="M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11z" />
    <circle cx="12" cy="10" r="2.3" />
  </>,
);
export const Down = I(<path d="M5 9l7 7 7-7" />);
export const CloudOff = I(
  <>
    <path d="M3.5 3.5l17 17" />
    <path d="M8.2 5.9A6 6 0 0 1 18 9.5a4 4 0 0 1 2.7 6.3M5.5 18.5A4.5 4.5 0 0 1 4.8 9.7" />
    <path d="M7 18.5h9" />
  </>,
);
export const Clock = I(
  <>
    <circle cx="12" cy="12" r="8.5" />
    <path d="M12 7.5V12l3 2" />
  </>,
);
export const Slash = I(
  <>
    <circle cx="12" cy="12" r="8.5" />
    <path d="M6 6l12 12" />
  </>,
);
