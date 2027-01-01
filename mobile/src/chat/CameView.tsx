import { ScrollView, Text, View } from "react-native";
import { Icon } from "../page/Icon";
import type { Came, Note, Output } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { keptTogether } from "./keep";
import { LongText } from "./LongText";
import { ICON_SMALL, type Sheet } from "./look";
import { Rich } from "./Rich";
import { useFirstRows } from "./useFirstRows";

export function CameView({
  title,
  came,
  styles,
  scheme,
}: {
  readonly title: string;
  readonly came: Came;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const firstRows = useFirstRows();
  const shown = firstRows(came.said);
  return (
    <View testID="came" style={styles.came}>
      {came.note === null ? null : (
        <NoteView note={came.note} styles={styles} scheme={scheme} />
      )}
      {came.body.length === 0 ? null : shown === null ? (
        <Rich blocks={came.body} alone styles={styles} />
      ) : (
        <View style={styles.outputBoxed}>
          <LongText
            title={title}
            text={came.said}
            shown={shown}
            look="outputText"
            styles={styles}
            scheme={scheme}
          />
        </View>
      )}
      {came.outputs.map((output) => (
        <View key={output.id} style={styles.output}>
          <Text style={styles.outputLabel}>{output.label}</Text>
          <OutputBox output={output} styles={styles} scheme={scheme} />
        </View>
      ))}
    </View>
  );
}

function OutputBox({
  output,
  styles,
  scheme,
}: {
  readonly output: Output;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const firstRows = useFirstRows();
  const shown = firstRows(output.text);
  if (shown !== null) {
    return (
      <View testID="came-output" style={styles.outputBoxed}>
        <LongText
          title={output.label}
          text={output.text}
          shown={shown}
          look="outputText"
          styles={styles}
          scheme={scheme}
        />
      </View>
    );
  }
  return (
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
        <Icon
          name="alert-circle-outline"
          size={ICON_SMALL}
          wideSize={ICON_SMALL}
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
