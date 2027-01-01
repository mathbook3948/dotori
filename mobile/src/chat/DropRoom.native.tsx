import type { ReactNode } from "react";
import type { Sheet } from "./look";

export function DropRoom({
  children,
}: {
  readonly sheet: Sheet;
  readonly children: ReactNode;
}) {
  return children;
}
