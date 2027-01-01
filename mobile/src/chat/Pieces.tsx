import { Text } from "react-native";
import { Sought } from "../find/Found";
import type { Piece } from "./drawn";
import type { Sheet } from "./look";
import { openPage } from "./openPage";

function PieceText({
  piece,
  owner,
  styles,
}: {
  readonly piece: Piece;
  readonly owner: boolean;
  readonly styles: Sheet;
}) {
  const { link } = piece;
  return (
    <Text
      testID={link === null ? undefined : "link"}
      accessibilityRole={link === null ? undefined : "link"}
      onPress={link === null ? undefined : () => openPage(link)}
      style={[
        piece.bold ? styles.bold : null,
        piece.italic ? styles.italic : null,
        piece.strike ? styles.strike : null,
        link === null ? null : piece.strike ? styles.linkStruck : styles.link,
        link === null || owner ? null : styles.linkColor,
      ]}
    >
      <Sought text={piece.text} owner={owner} styles={styles} />
    </Text>
  );
}

export function Pieces({
  pieces,
  owner = false,
  styles,
}: {
  readonly pieces: readonly Piece[];
  readonly owner?: boolean;
  readonly styles: Sheet;
}) {
  return pieces.map((piece) => (
    <PieceText key={piece.id} piece={piece} owner={owner} styles={styles} />
  ));
}
