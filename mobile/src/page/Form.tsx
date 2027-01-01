import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import type { Piece } from "../link/link";
import { placed } from "../theme";
import { Pieces } from "./Pieces";

export function FormGroup({
  title,
  about = "",
  children,
}: {
  readonly title: string;
  readonly about?: string;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <View style={styles.formGroup}>
      {title === "" ? null : (
        <View style={styles.formNames}>
          <Text accessibilityRole="header" style={styles.formName}>
            {title}
          </Text>
          {about === "" ? null : (
            <Text style={styles.formNote}>{keptTogether(about)}</Text>
          )}
        </View>
      )}
      {children}
    </View>
  );
}

export function FormNotes({
  under,
  wrong,
}: {
  readonly under: string | null;
  readonly wrong: string | null;
}) {
  const styles = useSheet();
  return (
    <>
      {under === null || under === "" ? null : (
        <Text style={styles.formNote}>{keptTogether(under)}</Text>
      )}
      {wrong === null ? null : (
        <Text testID="setting-note" style={styles.formAlarm}>
          {keptTogether(wrong)}
        </Text>
      )}
    </>
  );
}

const formLooks = {
  field: { line: "formLine", label: "formLabelField", held: "formField" },
  tiles: { line: "formLineTiles", label: "formLabelField", held: "formField" },
  part: { line: "formLineBeside", label: "formLabel", held: "formField" },
  track: { line: "formLineTrack", label: "formLabel", held: "formTrack" },
  roomy: { line: "formLineTrack", label: "formLabel", held: "formRoomy" },
  control: { line: "formLineBeside", label: "formLabel", held: "formEnd" },
} as const;

export function FormRow({
  label,
  under = null,
  hint = [],
  wrong = null,
  warns,
  holds,
  least = 0,
  children,
}: {
  readonly label: string;
  readonly under?: string | null;
  readonly hint?: readonly Piece[] | undefined;
  readonly wrong?: string | null;
  readonly warns?: string | undefined;
  readonly holds: keyof typeof formLooks;
  readonly least?: number;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  const look = formLooks[holds];
  return (
    <View style={styles.formRow}>
      <View style={styles[look.line]}>
        <Text style={styles[look.label]}>{label}</Text>
        <View
          style={[
            styles[look.held],
            least === 0 ? null : placed({ flexBasis: least }),
          ]}
        >
          {children}
        </View>
      </View>
      {hint.length === 0 ? null : <Pieces pieces={hint} />}
      {warns === undefined ? null : (
        <Text style={styles.tableWarn}>{keptTogether(warns)}</Text>
      )}
      <FormNotes under={under} wrong={wrong} />
    </View>
  );
}
