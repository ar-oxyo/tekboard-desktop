// The drawing at the heart of Phone: this computer, a link, and the phone with a mini "Aujourd'hui"
// page. Drawn with the design tokens (it follows light, dark and the design in use). The link
// flows while pairing; the flow stops under reduced motion, in light mode and with animations off.
import { cn } from "../../components/ui";
import { t } from "../../lib/i18n";

export type LinkState = "idle" | "linking" | "linked";

export function PhoneArt({ state = "idle", className }: { state?: LinkState; className?: string }) {
  return (
    <svg viewBox="0 0 440 280" role="img" aria-label={t("Ton ordinateur et ton téléphone, reliés")} className={cn("phone-art h-auto w-full", className)} data-link={state}>
      {/* This computer */}
      <g>
        <rect x="14" y="76" width="150" height="102" rx="8" className="fill-surface stroke-line-strong" strokeWidth="1.5" />
        <rect x="24" y="86" width="130" height="82" rx="3" className="fill-well" />
        <rect x="34" y="98" width="52" height="6" rx="3" className="fill-ink/30" />
        <rect x="34" y="112" width="86" height="4" rx="2" className="fill-ink/15" />
        <rect x="34" y="122" width="70" height="4" rx="2" className="fill-ink/15" />
        <rect x="34" y="140" width="40" height="14" rx="3" className="fill-accent" />
        <path d="M4 192h170l-10 8H14z" className="fill-surface stroke-line-strong" strokeWidth="1.5" strokeLinejoin="round" />
      </g>

      {/* The link */}
      <path d="M176 128 C 206 128, 206 128, 250 128" fill="none" strokeWidth="2" strokeLinecap="round" className={cn(state === "linked" ? "stroke-ok" : "stroke-accent", state === "linking" && "phone-flow", state === "idle" && "stroke-line-strong")} strokeDasharray={state === "linked" ? undefined : "2 8"} />
      {state === "linked" && (
        <g>
          <circle cx="213" cy="128" r="11" className="fill-bg stroke-ok" strokeWidth="1.5" />
          <path d="M207.5 128.5l4 4 7-8" fill="none" className="stroke-ok" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
        </g>
      )}

      {/* The phone, with its mini Today page */}
      <g>
        <rect x="258" y="8" width="160" height="264" rx="26" className="fill-surface stroke-fg" strokeWidth="2" />
        <rect x="268" y="18" width="140" height="244" rx="18" className="fill-bg" />
        <rect x="318" y="26" width="40" height="9" rx="4.5" className="fill-fg" />
        <text x="282" y="64" className="fill-fg" fontSize="15" fontWeight="700" style={{ fontFamily: "var(--font-display)" }}>
          {t("Aujourd'hui")}
        </text>
        <rect x="282" y="76" width="64" height="5" rx="2.5" className="fill-faint" />
        {/* a hand-in, the urgent one in orange ink */}
        <rect x="282" y="94" width="112" height="44" rx="8" className="fill-accent-2/15" />
        <rect x="292" y="104" width="46" height="6" rx="3" className="fill-accent-2" />
        <rect x="292" y="118" width="84" height="5" rx="2.5" className="fill-ink/35" />
        {/* the day's events */}
        {[0, 1].map((i) => (
          <g key={i} transform={`translate(0 ${i * 38})`}>
            <rect x="282" y="150" width="3" height="28" rx="1.5" className="fill-accent" />
            <rect x="292" y="152" width="30" height="5" rx="2.5" className="fill-faint" />
            <rect x="292" y="164" width={i ? 78 : 92} height="6" rx="3" className="fill-ink/35" />
          </g>
        ))}
        {/* a progress bar */}
        <rect x="282" y="236" width="112" height="5" rx="2.5" className="fill-ink/10" />
        <rect x="282" y="236" width="68" height="5" rx="2.5" className="fill-accent" />
      </g>
    </svg>
  );
}
