import type { FactRow, MemoryList, MemorySection } from "../link/link";

export const RECENT = "recent";

export type Item =
  | {
      readonly kind: "head";
      readonly id: string;
      readonly section: MemorySection;
      readonly first: boolean;
    }
  | {
      readonly kind: "fact";
      readonly id: string;
      readonly row: FactRow;
    };

export type Aside = { readonly after: string; readonly row: FactRow };

function factItem(row: FactRow): Item {
  return { kind: "fact", id: row.id, row };
}

function withAside(items: readonly Item[], aside: Aside | null) {
  if (aside === null || items.some((item) => item.id === aside.row.id)) {
    return items;
  }
  const at = items.findIndex((item) => item.id === aside.after);
  if (at < 0) {
    return items;
  }
  return [
    ...items.slice(0, at + 1),
    factItem(aside.row),
    ...items.slice(at + 1),
  ];
}

export function itemsOf(
  list: MemoryList,
  part: string,
  aside: Aside | null,
): readonly Item[] {
  if (list.query !== "") {
    return withAside(list.facts.map(factItem), aside);
  }
  const sections = list.parts.find(({ id }) => id === part)?.sections ?? [];
  const items = sections.flatMap((section, at): readonly Item[] => [
    { kind: "head", id: `head-${section.id}`, section, first: at === 0 },
    ...section.facts.map(factItem),
  ]);
  return withAside(items, aside);
}

export function partHolding(list: MemoryList, fact: string): string | null {
  return (
    list.parts.find(({ sections }) =>
      sections.some(({ facts }) => facts.some(({ id }) => id === fact)),
    )?.id ?? null
  );
}
