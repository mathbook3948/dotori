import { listens } from "../listens";

type Row = {
  readonly offsetTop: number;
  readonly offsetHeight: number;
  readonly isConnected: boolean;
};

type Content = { readonly children: ArrayLike<Row> };

type Rolled = {
  scrollTop: number;
  readonly clientHeight: number;
  readonly firstElementChild: Content | null;
  addEventListener(
    kind: "scroll" | "touchstart" | "touchend" | "touchcancel",
    then: (event: { readonly touches?: ArrayLike<unknown> }) => void,
    how: { readonly passive: true },
  ): void;
};

declare const ResizeObserver: new (then: () => void) => {
  observe(content: object): void;
};

declare const CSS: {
  readonly supports: (name: string, value: string) => boolean;
};

export const STILL_MS = 150;

const kept = new WeakSet<object>();

function isRolled(node: unknown): node is Rolled {
  return listens(node) && "scrollTop" in node;
}

export function rowAt(rows: ArrayLike<Row>, offset: number): Row | undefined {
  let from = 0;
  let to = rows.length;
  while (from < to) {
    const middle = (from + to) >> 1;
    const row = rows[middle];
    if (row !== undefined && row.offsetTop + row.offsetHeight <= offset) {
      from = middle + 1;
    } else {
      to = middle;
    }
  }
  return rows[from];
}

export function placeHeld(
  rolled: Pick<Rolled, "scrollTop" | "clientHeight">,
  content: Content,
  anchored: boolean,
): () => void {
  let row: Row | undefined;
  let top = 0;

  function look() {
    row = rowAt(content.children, rolled.scrollTop + rolled.clientHeight / 2);
    top = row?.offsetTop ?? 0;
  }

  look();
  return () => {
    const moved = row?.isConnected === true ? row.offsetTop - top : 0;
    if (moved !== 0 && (!anchored || rolled.scrollTop <= 0)) {
      rolled.scrollTop += moved;
    }
    look();
  };
}

function keepStill(rolled: Rolled, content: Content, onStill: () => void) {
  const hold = placeHeld(
    rolled,
    content,
    CSS.supports("overflow-anchor", "auto"),
  );
  let touched = false;
  let stilling: ReturnType<typeof setTimeout> | null = null;

  function wait() {
    if (stilling !== null) {
      clearTimeout(stilling);
    }
    stilling = touched ? null : setTimeout(onStill, STILL_MS);
  }

  function moved() {
    hold();
    wait();
  }

  const how = { passive: true } as const;
  rolled.addEventListener("scroll", moved, how);
  for (const kind of ["touchstart", "touchend", "touchcancel"] as const) {
    rolled.addEventListener(
      kind,
      ({ touches }) => {
        touched = (touches?.length ?? 0) > 0;
        wait();
      },
      how,
    );
  }
  new ResizeObserver(moved).observe(content);
}

export function stayPut(
  list: { readonly getScrollableNode: () => unknown } | null,
  onStill: () => void = () => {},
) {
  const rolled = list?.getScrollableNode();
  if (isRolled(rolled) && !kept.has(rolled) && rolled.firstElementChild) {
    kept.add(rolled);
    keepStill(rolled, rolled.firstElementChild, onStill);
  }
}
