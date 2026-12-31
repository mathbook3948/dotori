import type { Piece } from "../link/link";

type Step = { readonly id: string; readonly pieces: readonly Piece[] };

export function stepsInOrder(
  steps: readonly (readonly Piece[])[],
): readonly Step[] {
  return steps.map((pieces, at) => ({ id: String(at + 1), pieces }));
}
