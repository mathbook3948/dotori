import type { Job, JobEnd, JobNow, JobRan } from "../link/link";
import { filled, words } from "../words";
import { limitSaid } from "./days";

export type Ink = "text" | "muted" | "danger";

export type Going = {
  readonly said: string;
  readonly took: string | null;
  readonly ink: Ink;
  readonly running: boolean;
  readonly stoppable: boolean;
};

export type Row = {
  readonly id: string;
  readonly said: string;
  readonly when: string | null;
  readonly ink: Ink;
};

export function clock(span: number): string {
  const seconds = Math.floor(Math.max(span, 0) / 1000);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const rest = String(seconds % 60).padStart(2, "0");
  return hours > 0
    ? `${String(hours)}:${String(minutes).padStart(2, "0")}:${rest}`
    : `${String(minutes)}:${rest}`;
}

function endOf(job: Job, now: JobNow | undefined): JobEnd | null {
  if (now !== undefined && now.ended !== null) {
    return now.ended;
  }
  if (now !== undefined && job.ended !== null && now.started > job.ended.at) {
    return null;
  }
  return job.ended;
}

function endedWord(end: JobEnd, at: number): string {
  if (end.finished) {
    return words.jobFinished;
  }
  if (end.stopped === true) {
    return words.jobStopped;
  }
  if (end.noModel === true) {
    return words.jobNoModel;
  }
  return end.limit === undefined || end.limit === null
    ? words.jobFailed
    : limitSaid(end.limit.resets, at);
}

export function going(
  job: Job,
  now: JobNow | undefined,
  at: number,
  stopping = false,
): Going {
  const end = endOf(job, now);
  if (end !== null) {
    return {
      said: endedWord(end, at),
      took: now === undefined ? null : clock(end.at - now.started),
      ink: end.finished || end.stopped === true ? "muted" : "danger",
      running: false,
      stoppable: false,
    };
  }
  if (now === undefined) {
    return {
      said: stopping ? words.jobStopping : words.jobWaiting,
      took: null,
      ink: "muted",
      running: false,
      stoppable: !stopping,
    };
  }
  if (now.away === true) {
    return {
      said: words.jobAway,
      took: null,
      ink: "muted",
      running: false,
      stoppable: !stopping,
    };
  }
  return {
    said: stopping
      ? words.jobStopping
      : (now.steps.at(-1)?.said ?? words.jobStarted),
    took: clock(at - now.started),
    ink: "muted",
    running: true,
    stoppable: !stopping,
  };
}

export function ranOf(job: Job, now: JobNow | undefined): JobRan | null {
  return now?.ran ?? job.ran;
}

export function agentOf(ran: JobRan): string {
  return ran.model === null ? ran.provider : `${ran.provider} (${ran.model})`;
}

export function stepsHead(now: JobNow | undefined): string {
  return now === undefined || now.count === 0
    ? words.jobSteps
    : `${words.jobSteps} (${filled(words.jobCount, { n: String(now.count) })})`;
}

export function timeline(
  job: Job,
  now: JobNow | undefined,
  at: number,
): readonly Row[] {
  const end = endOf(job, now);
  const started = now?.started ?? 0;
  const skipped =
    now === undefined ? 0 : Math.max(now.count - now.steps.length, 0);
  const begun: readonly Row[] =
    now === undefined
      ? []
      : [
          {
            id: "started",
            said: words.jobStarted,
            when: clock(0),
            ink: "text",
          },
        ];
  const gap: readonly Row[] =
    skipped > 0 ? [{ id: "skipped", said: "…", when: null, ink: "muted" }] : [];
  const steps = (now?.steps ?? []).map((step): Row => ({
    id: `step-${step.id}`,
    said: step.said,
    when: clock(step.at - started),
    ink: "text",
  }));
  const ended: readonly Row[] =
    end === null
      ? []
      : [
          {
            id: "ended",
            said: endedWord(end, at),
            when: now === undefined ? null : clock(end.at - started),
            ink: end.finished || end.stopped === true ? "text" : "danger",
          },
        ];
  return [
    { id: "handed", said: words.jobHanded, when: null, ink: "text" },
    ...begun,
    ...gap,
    ...steps,
    ...ended,
  ];
}
