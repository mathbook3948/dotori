import type { ReactNode } from "react";
import type { Point } from "./store";

export function MenuSpot({
  children,
}: {
  readonly onAsk: ((spot: Point) => void) | null;
  readonly children: ReactNode;
}) {
  return children;
}
