import { useId } from "react";
import { coverOf, coverShapes, inksOf, misregister, type CoverChoice, type Shape } from "../lib/cover";

// The shared print: two inks, a halftone screen, a little off register. Used by the HUB (covers)
// and by `ui.tsx` (`Spot`, in empty states), so neither imports the other.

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
