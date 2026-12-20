import { Ionicons } from "@expo/vector-icons";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Toggle } from "../chat/Toggle";
import { tick } from "../feel";
import type { SettingsRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { OFF, ON } from "./store";
import { settings } from ".";

export function PartPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { opened } = useSyncExternalStore(
    settings.subscribe,
    settings.snapshot,
  );
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});

  function kept(row: SettingsRow) {
    const value = typed[row.id];
    if (value === undefined) {
      return;
    }
    settings.set(row.id, value);
    setTyped(
      Object.fromEntries(Object.entries(typed).filter(([id]) => id !== row.id)),
    );
  }

  return (
    <SafeAreaView
      testID="setting-page"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={opened?.title ?? ""} styles={styles} scheme={scheme} />
      <View style={styles.pageList}>
        {opened?.note === null || opened?.note === undefined ? null : (
          <View testID="setting-note" style={styles.settingNote}>
            <Text style={styles.pageWrongTitle}>{opened.note}</Text>
          </View>
        )}
        {opened === null ? null : (
          <FlatList
            data={opened.rows}
            keyExtractor={(row) => row.id}
            renderItem={({ item }) => (
              <Row
                row={item}
                typed={typed[item.id]}
                onType={(text) => setTyped({ ...typed, [item.id]: text })}
                onDone={() => kept(item)}
                styles={styles}
                scheme={scheme}
              />
            )}
            ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
            keyboardShouldPersistTaps="handled"
            keyboardDismissMode="interactive"
            style={styles.pageCard}
          />
        )}
      </View>
    </SafeAreaView>
  );
}

function Row({
  row,
  typed,
  onType,
  onDone,
  styles,
  scheme,
}: {
  readonly row: SettingsRow;
  readonly typed: string | undefined;
  readonly onType: (text: string) => void;
  readonly onDone: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const { value } = row;
  if (value.kind === "toggle") {
    return (
      <View style={styles.settingsRow}>
        <Label row={row} styles={styles} />
        <Toggle
          id={`setting-${row.id}`}
          label={row.label}
          on={value.on}
          onTurn={(on) => settings.set(row.id, on ? ON : OFF)}
          styles={styles}
        />
      </View>
    );
  }
  if (value.kind === "choice") {
    return (
      <View style={styles.settingField}>
        <Label row={row} styles={styles} />
        <View style={styles.settingChoices}>
          {value.options.map((option) => (
            <Pressable
              key={option.id}
              testID={`setting-${row.id}-${option.id}`}
              role="radio"
              aria-checked={option.id === value.chosen}
              onPress={() => {
                tick();
                settings.set(row.id, option.id);
              }}
              style={
                option.id === value.chosen
                  ? styles.settingChosen
                  : styles.settingChoice
              }
            >
              <Text
                style={
                  option.id === value.chosen
                    ? styles.settingChosenText
                    : styles.settingChoiceText
                }
              >
                {option.label}
              </Text>
            </Pressable>
          ))}
        </View>
      </View>
    );
  }
  if (value.kind === "text" || value.kind === "secret") {
    const secret = value.kind === "secret";
    const lines = value.kind === "text" ? value.lines : false;
    return (
      <View style={styles.settingField}>
        <Label row={row} styles={styles} />
        <TextInput
          testID={`setting-${row.id}`}
          accessibilityLabel={row.label}
          value={typed ?? (value.kind === "text" ? value.text : "")}
          onChangeText={onType}
          onBlur={onDone}
          onSubmitEditing={onDone}
          multiline={lines}
          maxLength={value.kind === "text" ? value.longest : undefined}
          secureTextEntry={secret}
          placeholder={
            value.kind === "secret" && value.set ? words.secretKept : undefined
          }
          placeholderTextColor={palette.muted}
          autoCapitalize="none"
          autoCorrect={!secret}
          style={lines ? styles.settingLines : styles.formInput}
        />
      </View>
    );
  }
  if (value.kind === "opens") {
    return (
      <View style={styles.settingsRow}>
        <Label row={row} styles={styles} />
        <Ionicons
          name="chevron-forward"
          size={ICON_SMALL}
          color={palette.muted}
        />
      </View>
    );
  }
  return (
    <View style={styles.settingsRow}>
      <Label row={row} styles={styles} />
      <Text selectable style={styles.settingShown}>
        {value.text}
      </Text>
    </View>
  );
}

function Label({
  row,
  styles,
}: {
  readonly row: SettingsRow;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.routineMain}>
      <Text style={styles.routineName}>{row.label}</Text>
      {row.under === null ? null : (
        <Text style={styles.routineUnder}>{keptTogether(row.under)}</Text>
      )}
    </View>
  );
}
