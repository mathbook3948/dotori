export function movedTo(
  ids: readonly string[],
  id: string,
  places: number,
): readonly string[] {
  const from = ids.indexOf(id);
  if (from === -1) {
    return ids;
  }
  const rest = ids.filter((other) => other !== id);
  const to = Math.min(rest.length, Math.max(0, from + places));
  return [...rest.slice(0, to), id, ...rest.slice(to)];
}

export function inOrder<T extends { readonly id: string }>(
  items: readonly T[],
  ids: readonly string[],
): readonly T[] {
  const named = new Set(ids);
  return [
    ...items.filter((item) => !named.has(item.id)),
    ...ids.flatMap((id) => items.filter((item) => item.id === id)),
  ];
}

export function draggedBy(
  moved: number,
  from: number,
  count: number,
  height: number,
): number {
  return Math.min((count - 1 - from) * height, Math.max(-from * height, moved));
}
