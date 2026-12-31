import type { HeadingName, MemoryList, MemorySection } from "./link";

export const GROUP = "group";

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

function headingsOf(
  list: MemoryList,
  change: (section: MemorySection) => MemorySection,
): MemoryList {
  const parts = list.parts.map((part) => ({
    ...part,
    sections: part.sections.map(change),
  }));
  return { ...list, parts };
}

function without(names: readonly HeadingName[], id: string) {
  return names.filter((name) => name.id !== id);
}

export function withoutAlias(list: MemoryList, id: string): MemoryList {
  return headingsOf(list, (section) =>
    section.kind === GROUP
      ? section
      : { ...section, names: without(section.names, id) },
  );
}

export function withoutGroupName(list: MemoryList, id: string): MemoryList {
  return headingsOf(list, (section) => ({
    ...section,
    names: section.kind === GROUP ? without(section.names, id) : section.names,
    groups: section.groups.map((group) => ({
      ...group,
      names: without(group.names, id),
    })),
  }));
}

export function withoutMember(
  list: MemoryList,
  entity: string,
  group: string,
): MemoryList {
  return headingsOf(list, (section) => ({
    ...section,
    groups:
      section.id === entity
        ? section.groups.filter(({ name }) => name !== group)
        : section.groups,
    members:
      section.kind === GROUP && section.name === group
        ? without(section.members, entity)
        : section.members,
  }));
}
