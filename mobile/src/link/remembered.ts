import type { MemoryList } from "./link";

export function withoutFact(list: MemoryList, id: string): MemoryList {
  const facts = list.facts.filter((row) => row.id !== id);
  const parts = list.parts.map((part) => {
    const sections = part.sections
      .map((section) => ({
        ...section,
        facts: section.facts.filter((row) => row.id !== id),
      }))
      .filter((section) => section.facts.length > 0);
    const held = sections.reduce((sum, one) => sum + one.facts.length, 0);
    return { ...part, count: part.count === null ? null : held, sections };
  });
  return {
    ...list,
    facts,
    parts: parts.filter((part) => part.sections.length > 0),
  };
}
