import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import { Character } from "../character/Character";
import { persona } from "../persona";
import { palettes, type Scheme } from "../theme";
import { filled, words } from "../words";
import { HEAD, ICON_SMALL, head, type Sheet } from "./look";
import { chat } from ".";

export function ChatHead({
  styles,
  scheme,
  running,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly running: readonly string[];
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

  return (
    <View testID="head" style={styles.head} pointerEvents="box-none">
      <Character
        side={HEAD}
        ground={palettes[scheme].canvas}
        scheme={scheme}
        moving={head}
      />
      {running.length === 0 ? (
        <View style={styles.name}>
          <Text style={styles.nameText}>{look.name}</Text>
        </View>
      ) : (
        <Running
          name={look.name}
          running={running}
          styles={styles}
          scheme={scheme}
        />
      )}
    </View>
  );
}

function Running({
  name,
  running,
  styles,
  scheme,
}: {
  readonly name: string;
  readonly running: readonly string[];
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const latest = running.at(-1);

  function open() {
    if (latest !== undefined) {
      tick();
      chat.openJob(latest);
    }
  }

  return (
    <Pressable
      testID="head-jobs"
      accessibilityRole="button"
      accessibilityLabel={filled(words.jobsRunning, {
        n: String(running.length),
      })}
      onPress={open}
      style={[styles.name, styles.nameRow]}
    >
      <Text style={styles.nameText}>{name}</Text>
      <Ionicons
        name="git-branch-outline"
        size={ICON_SMALL}
        color={palettes[scheme].muted}
      />
      {running.length > 1 ? (
        <Text style={styles.nameCount}>{String(running.length)}</Text>
      ) : null}
    </Pressable>
  );
}
