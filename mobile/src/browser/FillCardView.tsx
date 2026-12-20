import { useState } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { keptTogether } from "../chat/keep";
import { moving, type Sheet } from "../chat/look";
import type { Scheme } from "../theme";
import { filled, words } from "../words";
import type { CardField, FillCard } from "./screen";
import { Tick } from "./Tick";
import { browser } from ".";

export function FillCardView({
  card,
  styles,
  scheme,
}: {
  readonly card: FillCard;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [values, setValues] = useState<Readonly<Record<string, string>>>({});
  const [ticked, setTicked] = useState<Readonly<Record<string, boolean>>>({});
  const [keepTicked, setKeepTicked] = useState<boolean | null>(null);
  const [keepTyped, setKeepTyped] = useState<string | null>(null);
  const checks = Object.fromEntries(
    card.checks.map((check) => [check.id, ticked[check.id] ?? check.on]),
  );
  const keepOn = keepTicked ?? card.keep?.on ?? false;
  const keepId = keepTyped ?? card.keep?.id ?? "";

  function press(at: string) {
    tick();
    browser.press(card, at, {
      values,
      checks,
      keep: card.keep === null ? null : { on: keepOn, id: keepId },
    });
  }

  function later() {
    tick();
    browser.cardLater(card.id);
  }

  return (
    <Animated.View testID="fill-card" style={[styles.ask, moving.entering]}>
      <View>
        <Text style={styles.formTitle}>{keptTogether(card.title)}</Text>
        <Text style={styles.cardHost}>{card.host}</Text>
        {card.hint === null ? null : (
          <Text style={styles.askNote}>{keptTogether(card.hint)}</Text>
        )}
      </View>
      {card.fields.map((field) => (
        <Field
          key={field.id}
          field={field}
          value={values[field.id] ?? ""}
          onChange={(text) => setValues({ ...values, [field.id]: text })}
          styles={styles}
        />
      ))}
      {card.checks.map((check) => (
        <Tick
          key={check.id}
          testID={`card-check-${check.id}`}
          label={check.label}
          on={checks[check.id] ?? false}
          muted={false}
          onPress={() =>
            setTicked({ ...ticked, [check.id]: !(checks[check.id] ?? false) })
          }
          styles={styles}
          scheme={scheme}
        />
      ))}
      {card.keep === null ? null : (
        <Tick
          testID="card-keep"
          label={filled(words.keepAccount, { host: card.host })}
          on={keepOn}
          muted={false}
          onPress={() => setKeepTicked(!keepOn)}
          styles={styles}
          scheme={scheme}
        />
      )}
      {card.keep?.id !== null && card.keep !== null && keepOn ? (
        <Field
          field={{ id: "keep-id", label: words.keepId, secret: false }}
          value={keepId}
          onChange={setKeepTyped}
          styles={styles}
        />
      ) : null}
      {card.links.length === 0 ? null : (
        <View style={styles.cardLinks}>
          {card.links.map((link) => (
            <Pressable
              key={link.id}
              testID={`card-link-${link.id}`}
              accessibilityRole="link"
              onPress={() => press(link.id)}
            >
              <Text style={styles.cardLink}>{link.label}</Text>
            </Pressable>
          ))}
        </View>
      )}
      <View style={styles.askButtons}>
        <Pressable
          testID="card-later"
          accessibilityRole="button"
          onPress={later}
          style={styles.declineButton}
        >
          <Text style={styles.declineText}>{words.later}</Text>
        </Pressable>
        <Pressable
          testID="card-submit"
          accessibilityRole="button"
          onPress={() => press(card.submit.id)}
          style={styles.allowButton}
        >
          <Text style={styles.allowText}>{card.submit.label}</Text>
        </Pressable>
      </View>
    </Animated.View>
  );
}

function Field({
  field,
  value,
  onChange,
  styles,
}: {
  readonly field: CardField;
  readonly value: string;
  readonly onChange: (text: string) => void;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.askRow}>
      <Text style={styles.askLabel}>{field.label}</Text>
      <TextInput
        testID={`card-field-${field.id}`}
        value={value}
        onChangeText={onChange}
        secureTextEntry={field.secret}
        autoCapitalize="none"
        autoCorrect={false}
        textContentType={field.secret ? "password" : "none"}
        style={styles.formInput}
      />
    </View>
  );
}
