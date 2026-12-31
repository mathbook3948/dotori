import { Linking, Text } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import type { Piece } from "../link/link";
import { piecesInOrder } from "./pieceOrder";

export function Pieces({ pieces }: { readonly pieces: readonly Piece[] }) {
  const styles = useSheet();
  return (
    <Text style={styles.formNote}>
      {piecesInOrder(pieces).map((piece) =>
        piece.url === "" ? (
          keptTogether(piece.text)
        ) : (
          <Text
            key={piece.id}
            accessibilityRole="link"
            onPress={() => {
              void Linking.openURL(piece.url);
            }}
            style={styles.formPageLink}
          >
            {piece.text}
          </Text>
        ),
      )}
    </Text>
  );
}
