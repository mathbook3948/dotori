import { expect, test } from "bun:test";
import { resolveObjectURL } from "node:buffer";
import { writing } from "./writing";

test("a file that comes in pieces is handed to the browser as a file, not as text", async () => {
  const coming = writing("chart.png");
  coming.put(btoa("first "));
  coming.put(btoa("second"));
  const uri = coming.done();
  expect(uri).toStartWith("blob:");
  const kept = resolveObjectURL(uri);
  expect(kept?.type).toBe("image/png");
  expect(await kept?.text()).toBe("first second");
});
