import { Ionicons } from "@expo/vector-icons";
import { useId } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import type { Job, JobNow } from "../link/link";
import { Sheet, SheetHead } from "../page/Sheet";
import { sheet } from "../page/store";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { agentOf, going, ranOf, stepsHead, timeline, type Row } from "./jobs";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, type Sheet as Look } from "./look";
import { AgentMark } from "./AgentMark";
import { JobSaid } from "./JobSaid";
import { chat } from ".";

export function JobSheet({
  job,
  now,
  stopping,
  clock,
  styles,
  scheme,
}: {
  readonly job: Job;
  readonly now: JobNow | undefined;
  readonly stopping: boolean;
  readonly clock: number;
  readonly styles: Look;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const id = useId();
  const close = () => chat.closeJob(job.id);
  const state = going(job, now, clock, stopping);

  const ran = ranOf(job, now);

  function stop() {
    tick();
    chat.stopJob(job.id);
  }

  return (
    <Sheet id={id} testID="job-sheet" onClose={close}>
      <SheetHead id={id}>
        <View style={styles.jobSheetHead}>
          <View style={styles.jobMark}>
            <AgentMark
              agent={ran?.agent ?? null}
              size={ICON_SMALL}
              color={palette.muted}
            />
          </View>
          <View style={styles.jobWords}>
            <Text style={styles.jobSheetTitle}>
              {keptTogether(job.title)}
              {ran === null ? null : (
                <Text
                  testID="job-pc"
                  style={styles.jobPc}
                >{`  ${ran.pc}`}</Text>
              )}
            </Text>
            <JobSaid
              testID="job-sheet-said"
              said={state.said}
              took={state.took}
              failed={state.ink === "danger"}
              styles={styles}
            />
          </View>
          {state.stoppable ? (
            <Pressable
              testID="job-sheet-stop"
              accessibilityRole="button"
              accessibilityLabel={words.jobStop}
              onPress={stop}
              style={styles.iconButton}
            >
              <Ionicons
                name="stop-circle-outline"
                size={ICON}
                color={palette.muted}
              />
            </Pressable>
          ) : (
            <View style={styles.iconButton} />
          )}
          <Pressable
            testID="job-close"
            accessibilityRole="button"
            accessibilityLabel={words.jobClose}
            onPress={() => sheet.leave(id, close)}
            style={styles.iconButton}
          >
            <Ionicons name="close" size={ICON} color={palette.muted} />
          </Pressable>
        </View>
      </SheetHead>
      <FlatList
        testID="job-sheet-list"
        style={styles.jobSheetList}
        contentContainerStyle={styles.jobSheetBody}
        data={timeline(job, now, clock)}
        keyExtractor={(row) => row.id}
        ListHeaderComponent={
          <View>
            {ran === null ? null : (
              <View testID="job-agent" style={styles.jobSheetAgent}>
                <Text style={styles.jobSheetLabel}>{words.jobAgent}</Text>
                <Text selectable style={styles.jobAgent}>
                  {agentOf(ran)}
                </Text>
              </View>
            )}
            <Text style={styles.jobSheetLabel}>{stepsHead(now)}</Text>
          </View>
        }
        renderItem={({ item }) => <Step row={item} styles={styles} />}
        ListFooterComponent={<Brief brief={job.brief} styles={styles} />}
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

function Brief({
  brief,
  styles,
}: {
  readonly brief: string;
  readonly styles: Look;
}) {
  return brief === "" ? null : (
    <View testID="job-brief" style={styles.jobSheetPart}>
      <Text style={styles.jobSheetLabel}>{words.jobBrief}</Text>
      <Text selectable style={styles.jobBrief}>
        {brief}
      </Text>
    </View>
  );
}
