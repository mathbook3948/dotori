import { Text, View } from "react-native";
import type { Block } from "../link/link";
import type { Sheet } from "./look";
import { drawnOf, type Drawn, type DrawnCell, type Piece } from "./drawn";

function Pieces({
  pieces,
  styles,
}: {
  readonly pieces: readonly Piece[];
  readonly styles: Sheet;
}) {
  return pieces.map((piece) => (
    <Text
      key={piece.id}
      style={
        piece.look === "code"
          ? styles.inlineCode
          : piece.look === "bold"
            ? styles.bold
            : null
      }
    >
      {piece.text}
    </Text>
  ));
}

function Cell({
  cell,
  styles,
}: {
  readonly cell: DrawnCell;
  readonly styles: Sheet;
}) {
  return (
    <Text
      lineBreakStrategyIOS="hangul-word"
      style={
        cell.align === "center"
          ? styles.cellCenter
          : cell.align === "end"
            ? styles.cellEnd
            : styles.cell
      }
    >
      <Pieces pieces={cell.pieces} styles={styles} />
    </Text>
  );
}

function DrawnBlock({
  block,
  styles,
}: {
  readonly block: Drawn;
  readonly styles: Sheet;
}) {
  switch (block.kind) {
    case "gap":
      return <View style={styles.richGap} />;
    case "line":
      return (
        <Text lineBreakStrategyIOS="hangul-word" style={styles.lineText}>
          <Pieces pieces={block.pieces} styles={styles} />
        </Text>
      );
    case "heading":
      return (
        <Text lineBreakStrategyIOS="hangul-word" style={styles.heading}>
          <Pieces pieces={block.pieces} styles={styles} />
        </Text>
      );
    case "item":
      return (
        <View
          style={
            block.indent === 0
              ? styles.item
              : block.indent === 1
                ? styles.itemIn
                : styles.itemDeep
          }
        >
          <Text style={styles.mark}>{block.mark}</Text>
          <Text lineBreakStrategyIOS="hangul-word" style={styles.itemText}>
            <Pieces pieces={block.pieces} styles={styles} />
          </Text>
        </View>
      );
    case "code":
      return (
        <View style={styles.codeBlock}>
          <Text style={styles.codeText}>{block.text}</Text>
        </View>
      );
    case "table":
      return (
        <View>
          {block.rows.map((row) => (
            <View
              key={row.id}
              style={row.head ? styles.tableRow : styles.tableRowUnder}
            >
              {row.cells.map((cell) => (
                <Cell key={cell.id} cell={cell} styles={styles} />
              ))}
            </View>
          ))}
        </View>
      );
  }
}

export function Rich({
  blocks,
  styles,
}: {
  readonly blocks: readonly Block[];
  readonly styles: Sheet;
}) {
  return (
    <View testID="said" style={styles.rich}>
      {drawnOf(blocks).map((block) => (
        <DrawnBlock key={block.id} block={block} styles={styles} />
      ))}
    </View>
  );
}
