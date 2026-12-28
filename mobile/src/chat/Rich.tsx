import { Text, View } from "react-native";
import type { Block } from "../link/link";
import type { Sheet } from "./look";
import {
  drawnOf,
  type Drawn,
  type DrawnCell,
  type Piece,
  type Written,
} from "./drawn";
import { Pieces } from "./Pieces";
import { Snug } from "./Snug";
import { Units } from "./Units";

function Cell({
  cell,
  alone,
  styles,
}: {
  readonly cell: DrawnCell;
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  const { align, written } = cell;
  if (written.kind === "units") {
    return (
      <Units
        written={written}
        look={
          align === "center"
            ? "cellCenter"
            : align === "end"
              ? "cellEnd"
              : "cell"
        }
        alone={alone}
        styles={styles}
      />
    );
  }
  return (
    <Text
      lineBreakStrategyIOS="hangul-word"
      style={
        align === "center"
          ? styles.cellCenter
          : align === "end"
            ? styles.cellEnd
            : styles.cell
      }
    >
      <Pieces pieces={written.pieces} styles={styles} />
    </Text>
  );
}

function textOf(pieces: readonly Piece[]): string {
  return pieces.map((piece) => piece.text).join("");
}

function Wrapped({
  written,
  look,
  alone,
  styles,
}: {
  readonly written: Written;
  readonly look: "line" | "heading" | "item";
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  if (written.kind === "units") {
    return (
      <Units written={written} look={look} alone={alone} styles={styles} />
    );
  }
  return (
    <Snug said={textOf(written.pieces)} look={look} styles={styles}>
      <Pieces pieces={written.pieces} styles={styles} />
    </Snug>
  );
}

function DrawnBlock({
  block,
  alone,
  styles,
}: {
  readonly block: Drawn;
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  switch (block.kind) {
    case "gap":
      return <View style={styles.richGap} />;
    case "line":
    case "heading":
      return (
        <Wrapped
          written={block.written}
          look={block.kind}
          alone={alone}
          styles={styles}
        />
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
          <Wrapped
            written={block.written}
            look="item"
            alone={alone}
            styles={styles}
          />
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
                <Cell key={cell.id} cell={cell} alone={alone} styles={styles} />
              ))}
            </View>
          ))}
        </View>
      );
  }
}

export function Rich({
  blocks,
  alone,
  styles,
}: {
  readonly blocks: readonly Block[];
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  return (
    <View testID="said" style={styles.rich}>
      {drawnOf(blocks).map((block) => (
        <DrawnBlock
          key={block.id}
          block={block}
          alone={alone}
          styles={styles}
        />
      ))}
    </View>
  );
}
