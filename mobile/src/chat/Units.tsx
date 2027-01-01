import { Text, useWindowDimensions, View } from "react-native";
import { Sought } from "../find/Found";
import { SPACE_EM } from "../font";
import { placed, typography } from "../theme";
import type { Part, Unit, Written } from "./drawn";
import type { Sheet } from "./look";
import { openPage } from "./openPage";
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

type Code = Extract<Part, { readonly kind: "code" }>;

function CodeText({
  part: { text, link },
  styles,
}: {
  readonly part: Code;
  readonly styles: Sheet;
}) {
  if (link === null) {
    return (
      <Text style={styles.inlineCodeText}>
        <Sought text={text} styles={styles} />
      </Text>
    );
  }
  return (
    <Text
      testID="link"
      accessibilityRole="link"
      onPress={() => openPage(link)}
      style={[styles.inlineCodeText, styles.link, styles.linkColor]}
    >
      <Sought text={text} styles={styles} />
    </Text>
  );
}

function CodePart({
  part,
  longest,
  styles,
}: {
  readonly part: Code;
  readonly longest: boolean;
  readonly styles: Sheet;
}) {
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
      <CodeText part={part} styles={styles} />
    </View>
  );
}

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
    return <CodePart part={part} longest={longest} styles={styles} />;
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
}: {
  readonly unit: Unit;
  readonly look: UnitsLook;
  readonly space: number;
  readonly styles: Sheet;
}) {
  const after = unit.spaced ? space : 0;
  return (
    <View style={[styles.unit, placed({ marginRight: after })]}>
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

export function Units({
  written,
  look,
  share,
  alone,
  styles,
}: {
  readonly written: UnitsWritten;
  readonly look: UnitsLook;
  readonly share?: number;
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  const { fontScale } = useWindowDimensions();
  const { fontSize } = look === "heading" ? typography.title : typography.body;
  const space = SPACE_EM * fontSize * fontScale;
  return (
    <View
      accessible={alone}
      accessibilityLabel={alone ? written.said : undefined}
      style={[
        styles[BOXES[look]],
        share === undefined ? null : placed({ flexGrow: share }),
      ]}
    >
      {written.units.map((unit) => (
        <UnitView
          key={unit.id}
          unit={unit}
          look={look}
          space={space}
          styles={styles}
        />
      ))}
    </View>
  );
}
