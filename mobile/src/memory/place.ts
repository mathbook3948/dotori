import { useState } from "react";
import type { FactRow, MemoryList } from "../link/link";
import { itemsOf, partHolding, RECENT, type Aside } from "./listed";
import { memory } from ".";

export type Place = {
  readonly id: string;
  readonly open: string | null;
  readonly aside: Aside | null;
  readonly turn: (part: string) => void;
  readonly choose: (fact: string) => void;
  readonly follow: (row: FactRow) => void;
};

export function usePlace(
  list: MemoryList | null,
  initialPart: string | null,
  initialFact: string | null,
): Place {
  const [turned, setTurned] = useState(initialPart);
  const [open, setOpen] = useState(initialFact);
  const [aside, setAside] = useState<Aside | null>(null);
  const sought =
    list === null || initialFact === null
      ? null
      : partHolding(list, initialFact);
  const id = turned ?? sought ?? RECENT;

  function lists(fact: string): boolean {
    return (
      list !== null && itemsOf(list, id, null).some((item) => item.id === fact)
    );
  }

  return {
    id,
    open,
    aside,
    turn(part) {
      memory.search("");
      setTurned(part);
      setOpen(null);
      setAside(null);
    },
    choose(fact) {
      if (open === fact) {
        setOpen(null);
        return;
      }
      memory.open(fact);
      setOpen(fact);
    },
    follow(row) {
      memory.open(row.id);
      setOpen(row.id);
      if (list === null || lists(row.id)) {
        return;
      }
      const holding = partHolding(list, row.id);
      if (holding === null) {
        setAside({ after: open ?? "", row });
        return;
      }
      memory.search("");
      setTurned(holding);
      setAside(null);
    },
  };
}
