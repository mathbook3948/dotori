import { ratio } from "./ratio";
import type { Place } from "./store";
import { writing } from "./writing";

export const place: Place = { ratio, start: writing };

export function clearPlace() {}
