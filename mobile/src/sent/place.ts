import { ratio } from "./ratio";
import type { Place } from "./store";

const TYPES: ReadonlyMap<string, string> = new Map([
  ["png", "image/png"],
  ["jpg", "image/jpeg"],
  ["jpeg", "image/jpeg"],
  ["gif", "image/gif"],
  ["webp", "image/webp"],
]);

export const place: Place = {
  ratio,
  start(name) {
    let whole = "";
    const type =
      TYPES.get(name.split(".").at(-1)?.toLowerCase() ?? "") ??
      "application/octet-stream";
    return {
      put(data) {
        whole += data;
      },
      done: () => `data:${type};base64,${whole}`,
      drop() {
        whole = "";
      },
    };
  },
};

export function clearPlace() {}
