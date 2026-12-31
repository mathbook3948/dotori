import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import type { Piece } from "../link/link";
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
        <View>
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

export function FormRow({
  label,
  under = null,
  hint = [],
  wrong = null,
  warns,
  holds,
  children,
}: {
  readonly label: string;
  readonly under?: string | null;
  readonly hint?: readonly Piece[] | undefined;
  readonly wrong?: string | null;
  readonly warns?: string | undefined;
  readonly holds: "field" | "part" | "control";
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <View style={styles.formRow}>
      <View style={holds === "field" ? styles.formLine : styles.formLineBeside}>
        <Text
          style={holds === "field" ? styles.formLabelField : styles.formLabel}
        >
          {label}
        </Text>
        <View style={holds === "control" ? styles.formEnd : styles.formField}>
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
