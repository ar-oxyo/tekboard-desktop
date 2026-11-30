// The atelier's printed marks: a node's shape on the constellation (its kind, and for an idea
// how far it has been worked on: the ink fills as it matures), the generated cover of a HUB
// project (two Riso inks, out of register, one through a screen), and the small abstract
// prints of the empty states. Geometry only, no picture.
import { useId } from "react";
import type { IdeaMaturity } from "../../lib/api";
import { coverOf, coverShapes, inksOf, misregister, type CoverChoice, type Shape } from "../../lib/cover";
import type { NodeType } from "../../lib/hubIdeas";

export const NODE_R: Record<NodeType, number> = { idea: 13, technology: 11, research: 11, objective: 12, resource: 11, project: 20, note: 9, skill: 10 };

/** A node's mark, centred on 0,0, in world units. */
export function NodeMark({ type, maturity, seed, cover, became }: { type: NodeType; maturity: IdeaMaturity | null; seed: string; cover?: string | null; became?: boolean }) {
  const r = NODE_R[type];
  const ink = "var(--color-fg)";
  const paper = "var(--color-surface)";
  const line = { stroke: ink, strokeWidth: 1.6, vectorEffect: "non-scaling-stroke" as const };
  switch (type) {
    case "idea":
      return (
        <g>
          <circle r={r} fill={paper} {...line} />
          {maturity === "explored" && <path d={`M${-r} 0a${r} ${r} 0 0 0 ${r * 2} 0Z`} fill={ink} />}
          {maturity === "solid" && <circle r={r} fill={ink} />}
          {maturity === "raw" && <circle r={2.2} fill={ink} />}
          {became && <rect x={r * 0.45} y={-r * 1.15} width={8} height={8} rx={1.5} fill="var(--riso-teal)" stroke={paper} strokeWidth={1.2} />}
        </g>
      );
    case "technology":
      return <rect x={-r * 0.8} y={-r * 0.8} width={r * 1.6} height={r * 1.6} rx={2.5} transform="rotate(45)" fill={paper} {...line} />;
    case "research":
      return <circle r={r} fill={paper} {...line} strokeDasharray="3 2.5" />;
    case "objective":
      return (
        <g>
          <circle r={r} fill={paper} {...line} />
          <circle r={r * 0.45} fill="none" {...line} />
        </g>
      );
    case "resource":
      return <rect x={-r} y={-r * 0.72} width={r * 2} height={r * 1.44} rx={2.5} fill={paper} {...line} />;
    case "note":
      return <path d={`M${-r} ${-r}h${r * 1.3}l${r * 0.7} ${r * 0.7}v${r * 1.3}h${-r * 2}Z`} fill={paper} {...line} />;
    case "skill": {
      const pts = Array.from({ length: 6 }, (_, i) => `${Math.round(Math.cos((Math.PI / 3) * i) * r * 10) / 10},${Math.round(Math.sin((Math.PI / 3) * i) * r * 10) / 10}`).join(" ");
      return <polygon points={pts} fill={paper} stroke="var(--color-chart-2)" strokeWidth={1.6} vectorEffect="non-scaling-stroke" />;
    }
    case "project":
      return (
        <g>
          <svg x={-r * 1.3} y={-r} width={r * 2.6} height={r * 2} overflow="visible">
            <CoverArt seed={seed} choice={coverOf(cover, seed)} w={52} h={40} />
          </svg>
          <rect x={-r * 1.3} y={-r} width={r * 2.6} height={r * 2} rx={3} fill="none" {...line} />
        </g>
      );
  }
}

function ShapeEl({ s, fill, stroke }: { s: Shape; fill: string; stroke: string }) {
  if (s.t === "circle") return <circle cx={s.cx} cy={s.cy} r={s.r} fill={fill} />;
  if (s.t === "rect") return <rect x={s.x} y={s.y} width={s.w} height={s.h} rx={s.rx} fill={fill} />;
  return <path d={s.d} fill="none" stroke={stroke} strokeWidth={s.stroke} strokeLinecap="round" />;
}

/**
 * The print itself, `w`×`h` user units: paper, the second ink through a halftone screen and a
 * little off register, the first ink solid on top, overprinting where they meet.
 */
export function CoverArt({ seed, choice, w, h }: { seed: string; choice: CoverChoice; w: number; h: number }) {
  const id = useId().replace(/:/g, "");
  const { a, b } = coverShapes(seed, choice.pattern, w, h);
  const inks = inksOf(choice.inks);
  const reg = misregister(seed);
  const A = `var(--riso-${inks.a})`;
  const B = `var(--riso-${inks.b})`;
  const cell = Math.max(2.4, h / 26);
  return (
    <svg viewBox={`0 0 ${w} ${h}`} width="100%" height="100%" preserveAspectRatio="xMidYMid slice" aria-hidden>
      <defs>
        <pattern id={`scr${id}`} width={cell} height={cell} patternUnits="userSpaceOnUse" patternTransform="rotate(22)">
          <circle cx={cell / 2} cy={cell / 2} r={cell * 0.36} fill={B} />
        </pattern>
      </defs>
      <rect width={w} height={h} fill="var(--color-surface)" />
      <g transform={`translate(${reg.dx} ${reg.dy})`} style={{ mixBlendMode: "var(--overprint)" as never }}>
        {b.map((s, i) => (
          <ShapeEl key={i} s={s} fill={`url(#scr${id})`} stroke={B} />
        ))}
      </g>
      <g style={{ mixBlendMode: "var(--overprint)" as never }} opacity={0.92}>
        {a.map((s, i) => (
          <ShapeEl key={i} s={s} fill={A} stroke={A} />
        ))}
      </g>
    </svg>
  );
}

/** A project's cover as a block (list rows, the project's header). */
export function Cover({ seed, value, className, bare }: { seed: string; value: string | null | undefined; className?: string; /** No frame: the parent draws it. */ bare?: boolean }) {
  return (
    <span className={`block overflow-hidden ${bare ? "" : "rounded-sm border border-line"} ${className ?? ""}`} aria-hidden>
      <CoverArt seed={seed} choice={coverOf(value, seed)} w={160} h={100} />
    </span>
  );
}

/** Empty states: a few marks and threads, printed in two passes. */
export function IdeaArt({ variant = "seed", className }: { variant?: "seed" | "map" | "lab"; className?: string }) {
  const ink = "var(--color-fg)";
  const reg = "translate(2.5 1.5)";
  return (
    <svg viewBox="0 0 160 96" className={className ?? "h-24 w-40"} aria-hidden>
      {variant === "map" ? (
        <>
          <g transform={reg} opacity={0.55} style={{ mixBlendMode: "var(--overprint)" as never }}>
            <circle cx="52" cy="50" r="26" fill="var(--riso-aqua)" />
            <circle cx="112" cy="40" r="18" fill="var(--riso-pink)" />
          </g>
          <g stroke={ink} strokeWidth="1.4" fill="var(--color-surface)">
            <line x1="40" y1="44" x2="78" y2="62" />
            <line x1="78" y1="62" x2="116" y2="34" />
            <line x1="78" y1="62" x2="100" y2="80" strokeDasharray="3 3" />
            <circle cx="40" cy="44" r="7" />
            <circle cx="78" cy="62" r="9" />
            <circle cx="116" cy="34" r="6" />
            <circle cx="100" cy="80" r="5" />
          </g>
          <circle cx="78" cy="62" r="4" fill={ink} />
        </>
      ) : variant === "lab" ? (
        <>
          <g transform={reg} opacity={0.6} style={{ mixBlendMode: "var(--overprint)" as never }}>
            <rect x="46" y="18" width="70" height="56" rx="3" fill="var(--riso-sun)" />
          </g>
          <g stroke={ink} strokeWidth="1.4" fill="none">
            <rect x="44" y="16" width="70" height="56" rx="3" fill="var(--color-surface)" />
            <line x1="54" y1="32" x2="96" y2="32" />
            <line x1="54" y1="42" x2="104" y2="42" />
            <line x1="54" y1="52" x2="84" y2="52" />
          </g>
          <circle cx="114" cy="72" r="9" fill={ink} />
        </>
      ) : (
        <>
          <g transform={reg} opacity={0.55} style={{ mixBlendMode: "var(--overprint)" as never }}>
            <circle cx="80" cy="50" r="30" fill="var(--riso-teal)" />
          </g>
          <g stroke={ink} strokeWidth="1.4" fill="var(--color-surface)">
            <circle cx="80" cy="48" r="13" />
            <path d="M80 48m-13 0a13 13 0 0 0 26 0Z" fill={ink} />
          </g>
          <circle cx="44" cy="30" r="3" fill={ink} />
          <circle cx="122" cy="68" r="2.5" fill={ink} />
          <circle cx="118" cy="24" r="2" fill={ink} />
        </>
      )}
    </svg>
  );
}
