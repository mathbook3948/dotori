import { Ionicons } from "@expo/vector-icons";
import { FlatList, Pressable, Text, View } from "react-native";
import type { Job, JobNow } from "../link/link";
import { Sheet } from "../page/Sheet";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { going, stepsHead, timeline, type Row } from "./jobs";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, type Sheet as Look } from "./look";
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
  readonly styles: Look;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const state = going(job, now, clock);
  const said =
    state.took === null ? state.said : `${state.said} (${state.took})`;

  return (
    <Sheet testID="job-sheet" onClose={chat.closeJob}>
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
                    state.ink === "danger" ? styles.jobFailed : styles.jobSaid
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
    </Sheet>
  );
}

function Step({ row, styles }: { readonly row: Row; readonly styles: Look }) {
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
  readonly styles: Look;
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
