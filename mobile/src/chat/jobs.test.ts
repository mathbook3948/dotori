import { expect, test } from "bun:test";
import type { Job, JobNow } from "../link/link";
import { words } from "../words";
import { clock, going, stepsHead, timeline } from "./jobs";

const JOB: Job = {
  id: "j1",
  title: "Weekly weather",
  brief: "",
  at: 0,
  ended: null,
};

const NOW: JobNow = {
  id: "j1",
  started: 1000,
  steps: [
    { id: "4", at: 3500, said: "Searched the forecast" },
    { id: "5", at: 61_000, said: "Wrote notes.md" },
  ],
  count: 6,
  ended: null,
};

test("time taken reads as minutes and seconds, and hours once there are any", () => {
  expect(clock(0)).toBe("0:00");
  expect(clock(65_000)).toBe("1:05");
  expect(clock(3_725_000)).toBe("1:02:05");
  expect(clock(-5)).toBe("0:00");
});

test("a job says its latest step while it runs, and how it ended after", () => {
  expect(going(JOB, undefined, 0)).toEqual({
    said: words.jobWaiting,
    took: null,
    ink: "muted",
    running: false,
  });
  expect(going(JOB, NOW, 91_000)).toEqual({
    said: "Wrote notes.md",
    took: "1:30",
    ink: "muted",
    running: true,
  });
  const failed = { ...NOW, ended: { at: 11_000, finished: false } };
  expect(going(JOB, failed, 99_000)).toEqual({
    said: words.jobFailed,
    took: "0:10",
    ink: "danger",
    running: false,
  });
  const recorded = { ...JOB, ended: { at: 5, finished: true } };
  expect(going(recorded, undefined, 0).took).toBeNull();
  const resumed = { ...NOW, started: 2000, ended: null };
  expect(going(recorded, resumed, 5000)).toEqual({
    said: "Wrote notes.md",
    took: "0:03",
    ink: "muted",
    running: true,
  });
});

test("the steps run from handing to the end, and steps left out show as a gap", () => {
  const ended = { ...NOW, ended: { at: 70_000, finished: true } };
  expect(
    timeline(JOB, ended).map((row) => [row.id, row.said, row.when]),
  ).toEqual([
    ["handed", words.jobHanded, null],
    ["started", words.jobStarted, "0:00"],
    ["skipped", "…", null],
    ["step-4", "Searched the forecast", "0:02"],
    ["step-5", "Wrote notes.md", "1:00"],
    ["ended", words.jobFinished, "1:09"],
  ]);
  expect(stepsHead(NOW)).toContain("6");
  expect(stepsHead(undefined)).toBe(words.jobSteps);
});
