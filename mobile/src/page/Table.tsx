import { useState, type ReactNode } from "react";
import { Pressable, Text, View, type LayoutChangeEvent } from "react-native";
import Animated from "react-native-reanimated";
import { useSheet } from "../chat/desk";
import { ICON_SMALL } from "../chat/look";
import { moving } from "../chat/motion";
import { palettes, useScheme } from "../theme";
import { Confirm } from "./Confirm";
import { words, type Asked } from "../words";
import type { Glyph } from "./glyphs";
import { useHover } from "./hover";
import { Icon } from "./Icon";
import { Press } from "./Press";

export type Cell =
  | "tableNamed"
  | "tableNamedWide"
  | "tableRest"
  | "tableHalf"
  | "tableForty"
  | "tableMost"
  | "tableCount"
  | "tableSwitch"
  | "tableFiles"
  | "tableEnd";

export type Column = {
  readonly id: string;
  readonly name: string;
  readonly cell: Cell;
};

type Removes = {
  readonly testID: string;
  readonly label: string;
  readonly name: string;
  readonly asked: Asked;
  readonly ready?: boolean;
  readonly onAsk?: () => void;
  readonly run: () => void;
};

type Opens = {
  readonly label: string;
  readonly mark: Glyph;
  readonly run: () => void;
};

export function Table({
  testID,
  columns,
  ends,
  children,
}: {
  readonly testID?: string;
  readonly columns: readonly Column[];
  readonly ends: number;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <View testID={testID} style={styles.table}>
      {columns.length === 0 ? null : (
        <View style={styles.tableHead}>
          {columns.map((column) => (
            <View key={column.id} style={styles[column.cell]}>
              <Text numberOfLines={1} style={styles.tableHeadText}>
                {column.name}
              </Text>
            </View>
          ))}
          {ends > 0 ? <View style={styles.tableEnd} /> : null}
          {ends > 1 ? <View style={styles.tableEnd} /> : null}
        </View>
      )}
      {children}
    </View>
  );
}

export function TableLine({
  sought = false,
  onLayout,
  children,
}: {
  readonly sought?: boolean;
  readonly onLayout?: (event: LayoutChangeEvent) => void;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <View
      style={sought ? styles.tableLineSought : styles.tableLine}
      onLayout={onLayout}
    >
      {children}
    </View>
  );
}

export function TableRow({
  testID,
  removes = null,
  opens = null,
  children,
}: {
  readonly testID: string;
  readonly removes?: Removes | null;
  readonly opens?: Opens | null;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  const { hovered, enter, leave } = useHover();
  return (
    <View onPointerEnter={enter} onPointerLeave={leave}>
      {opens === null ? (
        <View testID={testID} style={styles.tableCells}>
          {children}
          <Ends hovered={hovered} removes={removes} mark={null} />
        </View>
      ) : (
        <Pressable
          testID={testID}
          accessibilityRole="button"
          accessibilityLabel={opens.label}
          onPress={opens.run}
          style={[styles.tableCells, hovered ? styles.over : null]}
        >
          {children}
          <Ends hovered={hovered} removes={removes} mark={opens.mark} />
        </Pressable>
      )}
    </View>
  );
}

function Ends({
  hovered,
  removes,
  mark,
}: {
  readonly hovered: boolean;
  readonly removes: Removes | null;
  readonly mark: Glyph | null;
}) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  return (
    <>
      {removes === null ? null : <Remove removes={removes} hovered={hovered} />}
      {mark === null ? null : (
        <View style={styles.tableEnd}>
          <Icon name={mark} size={ICON_SMALL} color={muted} />
        </View>
      )}
    </>
  );
}

export function Remove({
  removes,
  hovered,
}: {
  readonly removes: Removes;
  readonly hovered: boolean;
}) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Press
        testID={removes.testID}
        label={removes.label}
        onPress={() => {
          removes.onAsk?.();
          setAsking(true);
        }}
        styles={styles}
        look={hovered ? "tableButton" : "tableButtonAway"}
        over="overDanger"
      >
        <Icon name="trash-outline" size={ICON_SMALL} color={muted} />
      </Press>
      {asking && removes.ready !== false ? (
        <Confirm
          testID={removes.testID}
          ask={{
            name: removes.name,
            title: words.asks[removes.asked].title,
            yes: words.asks[removes.asked].yes,
          }}
          onYes={removes.run}
          onClose={() => setAsking(false)}
        />
      ) : null}
    </>
  );
}

export function NamedCell({
  cell,
  name,
  under,
  children,
}: {
  readonly cell:
    "tableNamed" | "tableNamedWide" | "tableHalf" | "tableForty" | "tableMost";
  readonly name: string;
  readonly under: string | null;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <View style={styles[cell]}>
      {children}
      <View style={styles.tableLines}>
        <Text numberOfLines={1} style={styles.tableName}>
          {name}
        </Text>
        <Under under={under} />
      </View>
    </View>
  );
}

function Under({ under }: { readonly under: string | null }) {
  const styles = useSheet();
  if (under === null) {
    return (
      <Animated.View
        testID="table-under-reading"
        style={[styles.tableReading, moving.breathing]}
      />
    );
  }
  return under === "" ? null : (
    <Text numberOfLines={1} style={styles.tableUnder}>
      {under}
    </Text>
  );
}
