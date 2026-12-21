import { Ionicons } from "@expo/vector-icons";
import { useRef, useSyncExternalStore, type ComponentRef } from "react";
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
  onOpen,
  running,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onOpen: (under: number) => void;
  readonly running: readonly string[];
}) {
  const shown = useRef<ComponentRef<typeof View>>(null);
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

  function opened() {
    tick();
    shown.current?.measureInWindow((_x, y, _width, height) => {
      onOpen(y + height);
    });
  }

  return (
    <View ref={shown} testID="head" style={styles.head}>
      <Pressable
        testID="avatar"
        accessibilityRole="button"
        accessibilityLabel={words.menu}
        onPress={opened}
      >
        <Character
          side={HEAD}
          ground={palettes[scheme].canvas}
          scheme={scheme}
          moving={head}
        />
      </Pressable>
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
