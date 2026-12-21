import { Ionicons } from "@expo/vector-icons";
import { FlatList, Modal, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import type { Job, JobNow } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { going, stepsHead, timeline, type Row } from "./jobs";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, moving, type Sheet } from "./look";
import { chat } from ".";

export function JobSheet({
  job,
  now,
  clock,
  styles,
  scheme,
}: {
  readonly job: Job;
  readonly now: JobNow | undefined;
  readonly clock: number;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const state = going(job, now, clock);
  const said =
    state.took === null ? state.said : `${state.said} (${state.took})`;

  return (
    <Modal
      transparent
      animationType="none"
      statusBarTranslucent
      navigationBarTranslucent
      onRequestClose={chat.closeJob}
    >
      <Animated.View style={[styles.scrim, moving.scrim]} />
      <Pressable
        testID="job-away"
        accessibilityRole="button"
        accessibilityLabel={words.jobClose}
        style={styles.overlay}
        onPress={chat.closeJob}
      />
      <Animated.View
        testID="job-sheet"
        style={[styles.jobSheetSpot, moving.sheet]}
        pointerEvents="box-none"
      >
        <SafeAreaView edges={["bottom"]} style={styles.jobSheet}>
          <FlatList
            style={styles.jobSheetList}
            contentContainerStyle={styles.jobSheetBody}
            data={timeline(job, now)}
            keyExtractor={(row) => row.id}
            ListHeaderComponent={
              <>
                <View style={styles.jobSheetHead}>
                  <View style={styles.jobMark}>
                    <Ionicons
                      name="git-branch-outline"
                      size={ICON_SMALL}
                      color={palette.muted}
                    />
                  </View>
                  <View style={styles.jobWords}>
                    <Text style={styles.jobSheetTitle}>
                      {keptTogether(job.title)}
                    </Text>
                    <Text
                      testID="job-sheet-said"
                      style={
                        state.ink === "danger"
                          ? styles.jobFailed
                          : styles.jobSaid
                      }
                    >
                      {keptTogether(said)}
                    </Text>
                  </View>
                  <Pressable
                    testID="job-close"
                    accessibilityRole="button"
                    accessibilityLabel={words.jobClose}
                    onPress={chat.closeJob}
                    style={styles.iconButton}
                  >
                    <Ionicons name="close" size={ICON} color={palette.muted} />
                  </Pressable>
                </View>
                <View style={styles.jobSheetFold}>
                  <Text style={styles.jobSheetLabel}>{stepsHead(now)}</Text>
                </View>
              </>
            }
            renderItem={({ item }) => <Step row={item} styles={styles} />}
            ListFooterComponent={<Asked about={job.about} styles={styles} />}
          />
        </SafeAreaView>
      </Animated.View>
    </Modal>
  );
}

function Step({ row, styles }: { readonly row: Row; readonly styles: Sheet }) {
  return (
    <View testID={`job-step-${row.id}`} style={styles.jobRow}>
      <Text
        style={
          row.ink === "danger"
            ? styles.jobRowFailed
            : row.ink === "muted"
              ? styles.jobRowMuted
              : styles.jobRowText
        }
      >
        {keptTogether(row.said)}
      </Text>
      {row.when === null ? null : (
        <Text style={styles.jobRowWhen}>{row.when}</Text>
      )}
    </View>
  );
}

function Asked({
  about,
  styles,
}: {
  readonly about: string;
  readonly styles: Sheet;
}) {
  return about === "" ? null : (
    <View testID="job-asked" style={styles.jobSheetPart}>
      <Text style={styles.jobSheetLabel}>{words.jobAsked}</Text>
      <Text selectable style={styles.jobAbout}>
        {about}
      </Text>
    </View>
  );
}
