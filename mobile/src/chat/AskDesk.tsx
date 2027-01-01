import { useState } from "react";
import { Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { Press } from "../page/Press";
import type { Ask, AskRow } from "../link/link";
import type { Scheme } from "../theme";
import { filled, words } from "../words";
import { AskValue } from "./AskValue";
import { keptTogether } from "./keep";
import type { Sheet } from "./look";
import { moving } from "./motion";
import {
  fieldsOf,
  firstOf,
  foldsRecords,
  isPaths,
  leadOf,
  namedOf,
  recordsOf,
  serverOf,
  toolOf,
} from "./records";

export function AskDesk({
  ask,
  open,
  unfolded,
  styles,
  scheme,
}: {
  readonly ask: Ask;
  readonly open: boolean;
  readonly unfolded: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const named = namedOf(ask);
  const fields = fieldsOf(ask);
  const folds = foldsRecords(ask);
  return (
    <>
      {toolOf(ask).map((row) => (
        <Tool key={row.id} tool={row.value} styles={styles} />
      ))}
      {named.length === 0 ? null : (
        <View style={styles.askAbout}>
          {named.map((row) => (
            <Text key={row.id} style={styles[NAMES[row.part ?? "about"]]}>
              {keptTogether(row.value)}
            </Text>
          ))}
        </View>
      )}
      {leadOf(ask).map((row) => (
        <AskValue
          key={row.id}
          row={row}
          whole={open}
          styles={styles}
          scheme={scheme}
        />
      ))}
      {fields.length === 0 ? null : (
        <View style={styles.askFields}>
          {fields.map((row) => (
            <Field
              key={row.id}
              row={row}
              open={open}
              styles={styles}
              scheme={scheme}
            />
          ))}
        </View>
      )}
      {folds && !unfolded ? null : (
        <Records ask={ask} folds={folds} styles={styles} />
      )}
    </>
  );
}

const NAMES = {
  tool: "askValue",
  lead: "askValue",
  name: "askTitle",
  code_name: "askCodeName",
  about: "askValue",
  paths: "askCode",
  records: "askValue",
} as const;

function Tool({
  tool,
  styles,
}: {
  readonly tool: string;
  readonly styles: Sheet;
}) {
  const [server, name] = serverOf(tool);
  return (
    <View testID="ask-tool" style={styles.askTool}>
      {server === "" ? null : <Text style={styles.askServer}>{server}</Text>}
      <Text style={styles.askToolName}>{name}</Text>
    </View>
  );
}

function Field({
  row,
  open,
  styles,
  scheme,
}: {
  readonly row: AskRow;
  readonly open: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View style={styles.askRow}>
      <Text style={styles.askLabel}>{row.label}</Text>
      {isPaths(row) ? (
        <Text style={styles.askCode}>{row.value}</Text>
      ) : (
        <AskValue row={row} whole={open} styles={styles} scheme={scheme} />
      )}
    </View>
  );
}

function Records({
  ask,
  folds,
  styles,
}: {
  readonly ask: Ask;
  readonly folds: boolean;
  readonly styles: Sheet;
}) {
  const [whole, setWhole] = useState(false);
  const records = recordsOf(ask);
  const shown = firstOf(records, whole);
  const left = records.length - shown.length;
  return records.length === 0 ? null : (
    <Animated.View
      testID="ask-records"
      style={[
        folds ? styles.askRecordsFolded : styles.askRecords,
        moving.entering,
      ]}
    >
      {shown.map((record) => (
        <View key={record.id} style={styles.askRecord}>
          {record.when === null ? null : (
            <Text style={styles.askRecordWhen}>{record.when}</Text>
          )}
          <Text style={styles.askRecordSaid}>{keptTogether(record.said)}</Text>
        </View>
      ))}
      {left === 0 ? null : (
        <Press
          testID="ask-records-more"
          onPress={() => setWhole(true)}
          styles={styles}
          look="foldButton"
          over="overRow"
        >
          <Text style={styles.askNote}>
            {filled(words.moreRecords, { count: String(left) })}
          </Text>
        </Press>
      )}
    </Animated.View>
  );
}
