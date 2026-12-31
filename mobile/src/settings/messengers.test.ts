import { expect, test } from "bun:test";
import { settingsPage } from "../link/samplesettings";
import { messengersOf } from "./messengers";

test("what a messenger needs stands under its own switch, and one that is off needs nothing", () => {
  const { rows } = settingsPage("messengers", { slack: "on" }, null);

  expect(
    messengersOf(rows).map(({ row, needs }) => [
      row.id,
      needs.map((need) => need.id),
    ]),
  ).toEqual([
    ["slack", ["slack:steps", "slack:owner", "slack:app", "slack:bot"]],
    ["telegram", []],
    ["discord", []],
  ]);
});
