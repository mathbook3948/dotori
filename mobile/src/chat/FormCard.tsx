import { useState } from "react";
import { Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { useWide } from "../room";
import type { Scheme } from "../theme";
import { words } from "../words";
import { CardSignIn } from "./CardSignIn";
import { Dots } from "./Dots";
import { FormButtons } from "./FormButtons";
import { keptTogether } from "./keep";
import type { Sheet } from "./look";
import { moving } from "./motion";
import { CardMark, SaidChip } from "./SaidChip";
import type { Filling } from "./store";
import { chat } from ".";

export function FormCard({
  card,
  styles,
  scheme,
}: {
  readonly card: Filling;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});
  const wide = useWide();
  const { form } = card;

  if (card.said !== null) {
    return (
      <SaidChip
        said={card.said}
        connector={form.connector === true}
        styles={styles}
        scheme={scheme}
      />
    );
  }

  function send(keep: boolean) {
    tick();
    const sent = chat.answerForm(
      form.id,
      keep
        ? Object.fromEntries(
            form.fields.map((field) => [field.id, typed[field.id] ?? ""]),
          )
        : null,
    );
    if (sent) {
      setTyped({});
    }
  }

  return (
    <Animated.View
      testID="form"
      style={[styles.raisedCard, card.fresh ? moving.entering : null]}
    >
      <View style={styles.formTop}>
        <View style={styles.failedHead}>
          <CardMark connector={form.connector === true} scheme={scheme} />
          <Text style={styles.raisedTitle}>{keptTogether(form.title)}</Text>
        </View>
        {form.lines.length === 0 ? null : (
          <Text style={styles.askNote}>
            {keptTogether(form.lines.join("\n"))}
          </Text>
        )}
      </View>
      <Fields
        card={card}
        typed={typed}
        styles={styles}
        onType={(id, text) => setTyped({ ...typed, [id]: text })}
        onDone={() => send(true)}
      />
      {form.onPc && !wide ? (
        <Text style={styles.askNote}>{keptTogether(words.signInOnPc)}</Text>
      ) : null}
      <End
        card={card}
        styles={styles}
        wide={wide}
        onLater={() => send(false)}
        onKeep={() => send(true)}
      />
    </Animated.View>
  );
}

function End({
  card,
  styles,
  wide,
  onLater,
  onKeep,
}: {
  readonly card: Filling;
  readonly styles: Sheet;
  readonly wide: boolean;
  readonly onLater: () => void;
  readonly onKeep: () => void;
}) {
  if (card.sent) {
    return (
      <View testID="form-working">
        <Dots styles={styles} />
      </View>
    );
  }
  const { onPc } = card.form;
  return onPc && wide ? (
    <CardSignIn card={card} styles={styles} onLater={onLater} />
  ) : (
    <FormButtons
      form={card.form}
      styles={styles}
      onLater={onLater}
      onKeep={onPc ? null : onKeep}
    />
  );
}

function Fields({
  card,
  typed,
  styles,
  onType,
  onDone,
}: {
  readonly card: Filling;
  readonly typed: Readonly<Record<string, string>>;
  readonly styles: Sheet;
  readonly onType: (id: string, text: string) => void;
  readonly onDone: () => void;
}) {
  const { form } = card;
  return form.fields.map((field) => (
    <View key={field.id} style={styles.askRow}>
      <Text style={styles.askLabel}>{field.label}</Text>
      <TextInput
        testID={`form-${field.id}`}
        value={typed[field.id] ?? ""}
        onChangeText={(text) => onType(field.id, text)}
        secureTextEntry={field.hidden}
        autoCapitalize="none"
        autoCorrect={false}
        textContentType={field.hidden ? "password" : "username"}
        editable={!card.sent}
        onSubmitEditing={() => {
          if (field.id === form.fields.at(-1)?.id) {
            onDone();
          }
        }}
        style={styles.formInput}
      />
    </View>
  ));
}
