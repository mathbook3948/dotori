import { expect, test } from "bun:test";
import { matching } from "./filter";
import { optionId, pickingStore, type Pressed } from "./store";

const FIELD = { x: 0, y: 0, width: 160, height: 38 };
const OPTIONS = [
  { id: "utc", label: "UTC" },
  { id: "seoul", label: "Seoul" },
  { id: "tokyo", label: "Tokyo" },
];

function opened(chosen: string) {
  const heard: ((pressed: Pressed) => void)[] = [];
  const revealed: string[] = [];
  const picked: string[] = [];
  const picking = pickingStore(
    { addEventListener: (_kind, then) => heard.push(then) },
    (id) => revealed.push(id),
  );
  picking.open({ id: "zone", options: OPTIONS, chosen, field: FIELD }, (id) =>
    picked.push(id),
  );
  let kept = 0;
  return {
    picking,
    revealed,
    picked,
    kept: () => kept,
    press(key: string, isComposing = false) {
      for (const hear of heard) {
        hear({
          key,
          isComposing,
          preventDefault() {
            kept += 1;
          },
        });
      }
    },
  };
}

test("a menu opens on what is chosen, and the arrows go around its ends", () => {
  const { picking, press, revealed, picked } = opened("tokyo");
  expect(picking.snapshot()?.at).toBe(2);
  press("ArrowDown");
  expect(picking.snapshot()?.at).toBe(0);
  press("ArrowUp");
  press("ArrowUp");
  expect(revealed.at(-1)).toBe(optionId("zone", 1));
  press("Enter");
  expect(picked).toEqual(["seoul"]);
  expect(picking.snapshot()).toBeNull();
});

test("a search starts at its first match, and Enter on no match picks nothing", () => {
  const { picking, press, picked } = opened("tokyo");
  picking.seek("seo");
  expect(picking.snapshot()?.at).toBe(0);
  expect(matching(OPTIONS, "seo").map(({ id }) => id)).toEqual(["seoul"]);
  picking.seek("paris");
  press("ArrowDown");
  press("Enter");
  expect(picked).toEqual([]);
  expect(picking.snapshot()?.query).toBe("paris");
});

test("keys are left alone while a syllable is being typed or no menu is open", () => {
  const { picking, press, picked, kept } = opened("utc");
  press("Enter", true);
  expect(picked).toEqual([]);
  picking.close();
  press("ArrowDown");
  expect(kept()).toBe(0);
});
