// Organisation: the tasks as one list in time order, and the projects with their real progress.
import { useState } from "preact/hooks";
import { daysBetween, dueLabel, isoDay, organise, projectNames, projectsOverview, type Bucket, type Copies, type ProjectLine, type Task } from "./data";
import { t } from "./i18n";
import { Empty, NotShared, ScreenHead, Section, shortDate, type Chrome } from "./ui";

const BUCKET: Record<Bucket, string> = {
  today: "Aujourd'hui",
  tomorrow: "Demain",
  soon: "Prochainement",
  priority: "Priorités",
  later: "Plus tard",
  done: "Terminées",
};

const STAGES: Record<string, string> = {
  idea: "Idée",
  concept: "Concept",
  prototype: "Prototype",
  mvp: "MVP",
  dev: "Développement",
  final: "Version finale",
  pitch: "Pitch",
  done: "Terminé",
};

export function OrganisationView({ c, now, chrome, initial }: { c: Copies; now: Date; chrome: Chrome; initial?: "tasks" | "projects" }) {
  const [seg, setSeg] = useState<"tasks" | "projects">(initial ?? "tasks");
  const today = isoDay(now);
  return (
    <>
      <ScreenHead title={t("Organisation")} chrome={chrome}>
        <div class="seg" role="group" aria-label={t("Vue")}>
          <button aria-pressed={seg === "tasks"} onClick={() => setSeg("tasks")}>
            {t("Tâches")}
          </button>
          <button aria-pressed={seg === "projects"} onClick={() => setSeg("projects")}>
            {t("Projets")}
          </button>
        </div>
      </ScreenHead>
      {seg === "tasks" ? <Tasks c={c} today={today} /> : <ProjectsSeg c={c} today={today} />}
    </>
  );
}

function Tasks({ c, today }: { c: Copies; today: string }) {
  if (!c.tasks) return <NotShared what={t("les tâches")} />;
  const names = projectNames(c.projects);
  const buckets = organise(c.tasks.tasks, today);
  if (!buckets.length) return <Empty>{t("Aucune tâche.")}</Empty>;
  return (
    <>
      {buckets.map((b) => (
        <Section title={t(BUCKET[b.bucket])} count={b.tasks.length} fold={b.bucket === "later" || b.bucket === "done"} key={b.bucket}>
          <ul class="list">
            {b.tasks.map((task) => (
              <TaskRow task={task} bucket={b.bucket} today={today} project={task.project ? names.get(task.project) : undefined} key={task.id} />
            ))}
          </ul>
        </Section>
      ))}
    </>
  );
}

function TaskRow({ task, bucket, today, project }: { task: Task; bucket: Bucket; today: string; project?: string }) {
  const n = task.dueDay ? daysBetween(today, task.dueDay) : null;
  const late = n !== null && n < 0 && !task.done;
  // The date says what the section does not already say.
  const when = task.done || n === null ? null : late ? t("en retard de {n} j", { n: -n }) : bucket === "today" ? null : bucket === "tomorrow" ? null : n <= 14 ? dueLabel(n) : shortDate(task.dueDay!);
  return (
    <li class={`line prio-${Math.min(3, task.priority)}${task.done ? " done" : ""}`}>
      <span class="line-main">
        <span class="line-title">{task.title}</span>
        {(project || (task.priority >= 2 && !task.done)) && (
          <span class="line-sub">
            {task.priority >= 2 && !task.done && (
              <span class="flag" aria-label={t("priorité {n}", { n: task.priority })}>
                {task.priority >= 3 ? t("haute") : t("moyenne")}
              </span>
            )}
            {project}
          </span>
        )}
      </span>
      {when && <span class={`when${late ? " urgent" : ""}`}>{when}</span>}
    </li>
  );
}

function ProjectsSeg({ c, today }: { c: Copies; today: string }) {
  if (!c.projects) return <NotShared what={t("les projets")} />;
  const o = projectsOverview(c.projects, c.tasks?.tasks, today);
  if (!o.active.length && !o.review.length && !o.finished.length) return <Empty>{t("Aucun projet pour l'instant.")}</Empty>;
  return (
    <>
      {o.active.length > 0 && (
        <Section title={t("En cours")} count={o.active.length}>
          <ul class="list">
            {o.active.map((p) => (
              <ProjectRow p={p} key={p.id || p.title} />
            ))}
          </ul>
        </Section>
      )}
      {o.review.length > 0 && (
        <Section title={t("En review finale")} count={o.review.length}>
          <ul class="list">
            {o.review.map((p) => (
              <ProjectRow p={p} key={p.id} />
            ))}
          </ul>
        </Section>
      )}
      {o.finished.length > 0 && (
        <Section title={t("Terminés récemment")} count={o.finished.length} fold>
          <ul class="list">
            {o.finished.map((p) => (
              <ProjectRow p={p} key={p.id || p.title} />
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}

function ProjectRow({ p }: { p: ProjectLine }) {
  const sub = [p.module, p.stage ? t(STAGES[p.stage] ?? p.stage) : null, p.day && p.inDays !== null && p.inDays < 0 && !p.late ? shortDate(p.day) : null].filter(Boolean).join(" · ");
  const pct = p.total ? Math.round((p.done / p.total) * 100) : null;
  return (
    <li class="line project">
      <span class="line-main">
        <span class="line-title">{p.title}</span>
        {sub && <span class="line-sub">{sub}</span>}
        {pct !== null && (
          <span class="progress">
            <span class="meter" aria-hidden="true">
              <i style={{ width: `${pct}%` }} />
            </span>
            <span class="faint small">{p.total === 1 ? t("{d} / 1 tâche", { d: p.done }) : t("{d} / {n} tâches", { d: p.done, n: p.total })}</span>
          </span>
        )}
      </span>
      {p.inDays !== null && (p.inDays >= 0 || p.late) && <span class={`when${p.late || p.inDays <= 2 ? " urgent" : ""}`}>{p.late ? t("en retard de {n} j", { n: -p.inDays }) : dueLabel(p.inDays)}</span>}
    </li>
  );
}
