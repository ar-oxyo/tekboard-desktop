// Pieces shared by the screens: the large title with the two phone actions, sections that
// fold, the loading skeleton, the freshness line.
import { useState } from "preact/hooks";
import { parseDay } from "./data";
import { getLang, t } from "./i18n";
import { Down, Gear, Refresh } from "./icons";

export const locale = () => (getLang() === "en" ? "en-GB" : "fr-FR");
export const longDay = (day: string) => parseDay(day).toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" });
export const shortDate = (day: string) => parseDay(day).toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "short" });

/** What the large title bar needs from the shell. */
export interface Chrome {
  busy: boolean;
  refresh: () => void;
  openPhone: () => void;
}

export function ScreenHead({ kicker, title, chrome, children }: { kicker?: string; title: string; chrome: Chrome; children?: preact.ComponentChildren }) {
  return (
    <header class="head">
      <div class="head-row">
        <div class="head-text">
          {kicker && <div class="kicker">{kicker}</div>}
          <h1 class="title">{title}</h1>
        </div>
        <div class="head-actions">
          <button class={`icon-btn${chrome.busy ? " spin" : ""}`} aria-label={t("Actualiser")} onClick={chrome.refresh}>
            <Refresh />
          </button>
          <button class="icon-btn" aria-label={t("Ce téléphone")} onClick={chrome.openPhone}>
            <Gear />
          </button>
        </div>
      </div>
      {children}
    </header>
  );
}

export function Section({ title, count, children, fold, quiet }: { title: string; count?: number; children: preact.ComponentChildren; fold?: boolean; quiet?: boolean }) {
  const [open, setOpen] = useState(!fold);
  return (
    <section class={`section${quiet ? " quiet" : ""}`}>
      {fold ? (
        <button class="section-head fold" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span>{title}</span>
          {count !== undefined && <span class="count">{count}</span>}
          <Down />
        </button>
      ) : (
        <h2 class="section-head">
          <span>{title}</span>
          {count !== undefined && <span class="count">{count}</span>}
        </h2>
      )}
      {open && children}
    </section>
  );
}

export function Empty({ children }: { children: string }) {
  return <p class="empty-line">{children}</p>;
}

export function NotShared({ what }: { what: string }) {
  return (
    <div class="state-card">
      <strong>{t("Ton ordinateur ne partage pas {what}.", { what })}</strong>
      <span>{t("Active-le dans Réglages › Confidentialité › Mobile.")}</span>
    </div>
  );
}

/** A thin line at the foot of a screen: how old what you see is. */
export function Fresh({ text, stale }: { text: string; stale: boolean }) {
  return (
    <p class={`fresh${stale ? " stale" : ""}`} role="status">
      {text}
    </p>
  );
}

export function Skeleton() {
  return (
    <div class="skeleton" aria-busy="true" aria-label={t("Chargement…")}>
      <div class="sk sk-hero" />
      <div class="sk sk-line w60" />
      <div class="sk sk-row" />
      <div class="sk sk-row" />
      <div class="sk sk-row" />
    </div>
  );
}
