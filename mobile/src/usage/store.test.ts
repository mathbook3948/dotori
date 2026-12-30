import { expect, test } from "bun:test";
import type { UsageReport } from "../link/link";
import { quietLink } from "../link/quiet";
import { usageStore } from "./store";

function counting() {
  const said: string[] = [];
  const { link, send } = quietLink({
    usage(span) {
      said.push(span);
      return true;
    },
  });
  return { link, said, send };
}

function report(span: UsageReport["span"]): UsageReport {
  return {
    span,
    spans: [],
    empty: null,
    total: "",
    totals: [],
    bars: [],
    models: { title: "", rows: [] },
    works: { title: "", rows: [] },
  };
}

test("only the answer for the chosen span shows, and a new line asks again", () => {
  const { link, said, send } = counting();
  const store = usageStore(link);
  const unsubscribe = store.subscribe(() => {});
  store.choose("week");
  send({ kind: "usage", usage: report("today") });
  expect(store.snapshot().report).toBeNull();
  send({ kind: "usage", usage: report("week") });
  expect(store.snapshot().report?.span).toBe("week");
  store.choose("week");
  send({ kind: "again" });
  expect(said).toEqual(["today", "week", "week"]);
  unsubscribe();
});
