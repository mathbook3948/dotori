import type { Piece } from "../link/link";

type Placed = Piece & { readonly id: string };

export function piecesInOrder(pieces: readonly Piece[]): readonly Placed[] {
  return pieces.map((piece, at) => ({ ...piece, id: String(at) }));
}
