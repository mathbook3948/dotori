import { Text } from "react-native";
import type { Piece } from "./drawn";
import type { Sheet } from "./look";

export function Pieces({
  pieces,
  styles,
}: {
  readonly pieces: readonly Piece[];
  readonly styles: Sheet;
}) {
  return pieces.map((piece) => (
    <Text
      key={piece.id}
      style={[
        piece.bold ? styles.bold : null,
        piece.italic ? styles.italic : null,
        piece.strike ? styles.strike : null,
      ]}
    >
      {piece.text}
    </Text>
  ));
}
