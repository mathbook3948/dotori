import { Ionicons } from "@expo/vector-icons";
import { ScrollView, Text, View } from "react-native";
import type { Came, Note } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { keptTogether } from "./keep";
import { ICON_SMALL, type Sheet } from "./look";
import { Rich } from "./Rich";

export function CameView({
  came,
  styles,
  scheme,
}: {
  readonly came: Came;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const said = came.body.length > 0;
  return (
    <View testID="came" style={styles.came}>
      {came.note === null ? null : (
        <NoteView note={came.note} styles={styles} scheme={scheme} />
      )}
      {said ? <Rich blocks={came.body} alone styles={styles} /> : null}
      {came.outputs.map((output) => (
        <View key={output.id} style={styles.output}>
          <Text style={styles.outputLabel}>{output.label}</Text>
          <ScrollView
            horizontal
            showsHorizontalScrollIndicator={false}
            style={styles.outputBox}
            contentContainerStyle={styles.outputPage}
          >
            <Text testID="came-output" selectable style={styles.outputText}>
              {output.text}
            </Text>
          </ScrollView>
        </View>
      ))}
    </View>
  );
}

function NoteView({
  note,
  styles,
  scheme,
}: {
  readonly note: Note;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (note.tone === "danger") {
    return (
      <View testID="came-note" style={styles.cameFailed}>
        <Ionicons
          name="alert-circle-outline"
          size={ICON_SMALL}
          color={palettes[scheme].danger}
        />
        <Text style={styles.failedLineText}>{note.text}</Text>
      </View>
    );
  }
  return (
    <Text
      testID="came-note"
      style={note.tone === "warn" ? styles.cameWarn : styles.cameNote}
    >
      {keptTogether(note.text)}
    </Text>
  );
}
