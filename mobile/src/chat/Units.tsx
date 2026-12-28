import { useRef, useState } from "react";
import { Text, useWindowDimensions, View } from "react-native";
import { SPACE_EM } from "../font";
import { placed, typography } from "../theme";
import type { Part, Unit, Written } from "./drawn";
import { fitOfBoxes, type Drawn } from "./fit";
import type { Sheet } from "./look";
import { Pieces } from "./Pieces";

type UnitsWritten = Extract<Written, { readonly kind: "units" }>;

export type UnitsLook =
  "line" | "heading" | "item" | "cell" | "cellCenter" | "cellEnd";

const BOXES = {
  line: "units",
  heading: "unitsHeading",
  item: "units",
  cell: "unitsCell",
  cellCenter: "unitsCellCenter",
  cellEnd: "unitsCellEnd",
} as const satisfies Record<UnitsLook, keyof Sheet>;

const SNUG = new Set<UnitsLook>(["line", "heading", "item"]);

function UnitPart({
  part,
  longest,
  look,
  styles,
}: {
  readonly part: Part;
  readonly longest: boolean;
  readonly look: UnitsLook;
  readonly styles: Sheet;
}) {
  if (part.kind === "code") {
    return (
      <View
        testID="inline-code"
        style={[
          styles.inlineCode,
          part.opens ? styles.inlineCodeOpens : null,
          part.closes ? styles.inlineCodeCloses : null,
          longest ? styles.unitLongest : null,
        ]}
      >
        <Text style={styles.inlineCodeText}>{part.text}</Text>
      </View>
    );
  }
  return (
    <Text
      style={[
        look === "heading" ? styles.unitTextHeading : styles.unitText,
        longest ? styles.unitLongest : null,
      ]}
    >
      <Pieces pieces={part.pieces} styles={styles} />
    </Text>
  );
}

function UnitView({
  unit,
  look,
  space,
  styles,
  onPlaced,
}: {
  readonly unit: Unit;
  readonly look: UnitsLook;
  readonly space: number;
  readonly styles: Sheet;
  readonly onPlaced: (id: string, drawn: Drawn) => void;
}) {
  const after = unit.spaced ? space : 0;
  return (
    <View
      style={[styles.unit, placed({ marginRight: after })]}
      onLayout={(event) => {
        const { x, y, width } = event.nativeEvent.layout;
        onPlaced(unit.id, { left: x, top: y, width: width + after });
      }}
    >
      {unit.parts.map((part) => (
        <UnitPart
          key={part.id}
          part={part}
          longest={part.id === unit.longest}
          look={look}
          styles={styles}
        />
      ))}
    </View>
  );
}

function UnitRows({
  written,
  look,
  alone,
  space,
  styles,
}: {
  readonly written: UnitsWritten;
  readonly look: UnitsLook;
  readonly alone: boolean;
  readonly space: number;
  readonly styles: Sheet;
}) {
  const [widest, setWidest] = useState<number | null>(null);
  const seen = useRef<ReadonlyMap<string, Drawn> | null>(null);

  function onPlaced(id: string, drawn: Drawn) {
    const next = new Map(seen.current ?? []).set(id, drawn);
    seen.current = next;
    if (widest === null && next.size === written.units.length) {
      setWidest(fitOfBoxes([...next.values()]));
    }
  }

  return (
    <View
      accessible={alone}
      accessibilityLabel={alone ? written.said : undefined}
      style={[
        styles[BOXES[look]],
        widest === null || !SNUG.has(look)
          ? null
          : placed({ maxWidth: widest }),
      ]}
    >
      {written.units.map((unit) => (
        <UnitView
          key={unit.id}
          unit={unit}
          look={look}
          space={space}
          styles={styles}
          onPlaced={onPlaced}
        />
      ))}
    </View>
  );
}

export function Units({
  written,
  look,
  alone,
  styles,
}: {
  readonly written: UnitsWritten;
  readonly look: UnitsLook;
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  const { width, fontScale } = useWindowDimensions();
  const drawing = {
    id: `${String(width)}|${String(fontScale)}|${written.said}`,
  };
  const { fontSize } = look === "heading" ? typography.title : typography.body;
  return (
    <UnitRows
      key={drawing.id}
      written={written}
      look={look}
      alone={alone}
      space={SPACE_EM * fontSize * fontScale}
      styles={styles}
    />
  );
}
