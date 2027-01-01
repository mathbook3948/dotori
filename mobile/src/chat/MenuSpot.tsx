import type { MouseEvent, ReactNode } from "react";
import type { Point } from "./store";

const styles = { spot: { display: "contents" } } as const;

export function MenuSpot({
  onAsk,
  children,
}: {
  readonly onAsk: ((spot: Point) => void) | null;
  readonly children: ReactNode;
}) {
  function asked(event: MouseEvent) {
    if (onAsk !== null) {
      event.preventDefault();
      onAsk({ x: event.clientX, y: event.clientY });
    }
  }

  return (
    <div style={styles.spot} onContextMenu={asked}>
      {children}
    </div>
  );
}
