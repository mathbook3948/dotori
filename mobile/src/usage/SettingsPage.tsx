import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { ICON, ICON_SMALL, sheets } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { tick } from "../feel";
import { connection } from "../pc";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import type { SettingsPart } from "../link/link";
import { settings } from "../settings";
import { SETTING } from "../settings/where";
import { USAGE } from "./where";

type Icon = keyof typeof Ionicons.glyphMap;

const PART_ICONS: Readonly<Record<SettingsPart, Icon>> = {
  index: "settings-outline",
  general: "options-outline",
  instructions: "document-text-outline",
  model: "sparkles-outline",
  connectors: "git-network-outline",
  vault: "lock-closed-outline",
  about: "information-circle-outline",
};

export function SettingsPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const palette = palettes[scheme];
  const router = useRouter();
  const { pc } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const { index } = useSyncExternalStore(settings.subscribe, settings.snapshot);
  const parts = (index?.rows ?? []).flatMap((row) =>
    row.value.kind === "opens"
      ? [{ id: row.id, label: row.label, part: row.value.part }]
      : [],
  );

  function openedPart(part: SettingsPart) {
    tick();
    settings.open(part);
    router.navigate(SETTING);
  }

  function opened() {
    tick();
    router.navigate(USAGE);
  }

  return (
    <SafeAreaView
      testID="settings"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.settings} styles={styles} scheme={scheme} />
      <View style={styles.pageList}>
        <View style={styles.pageCard}>
          {parts.map((shown) => (
            <View key={shown.id}>
              <Pressable
                testID={`settings-${shown.part}`}
                accessibilityRole="button"
                onPress={() => openedPart(shown.part)}
                style={styles.settingsRow}
              >
                <Ionicons
                  name={PART_ICONS[shown.part]}
                  size={ICON}
                  color={palette.muted}
                />
                <View style={styles.routineMain}>
                  <Text style={styles.routineName}>{shown.label}</Text>
                </View>
                <Ionicons
                  name="chevron-forward"
                  size={ICON_SMALL}
                  color={palette.muted}
                />
              </Pressable>
              <View style={styles.pageSeam} />
            </View>
          ))}
          <Pressable
            testID="settings-usage"
            accessibilityRole="button"
            onPress={opened}
            style={styles.settingsRow}
          >
            <Ionicons
              name="stats-chart-outline"
              size={ICON}
              color={palette.muted}
            />
            <View style={styles.routineMain}>
              <Text style={styles.routineName}>{words.usage}</Text>
            </View>
            <Ionicons
              name="chevron-forward"
              size={ICON_SMALL}
              color={palette.muted}
            />
          </Pressable>
          {pc === null ? null : (
            <View>
              <View style={styles.pageSeam} />
              <View testID="settings-pc" style={styles.settingsRow}>
                <Ionicons
                  name="desktop-outline"
                  size={ICON}
                  color={palette.muted}
                />
                <View style={styles.routineMain}>
                  <Text style={styles.routineUnder}>{words.thisPc}</Text>
                  <Text style={styles.routineName}>{pc.name}</Text>
                  <Text style={styles.routineUnder}>{pc.address}</Text>
                </View>
              </View>
            </View>
          )}
        </View>
      </View>
    </SafeAreaView>
  );
}
