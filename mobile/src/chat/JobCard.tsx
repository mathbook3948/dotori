import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { going, ranOf } from "./jobs";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, type Sheet } from "./look";
import { moving } from "./motion";
import { AgentMark } from "./AgentMark";
import { JobSaid } from "./JobSaid";
import type { Handed } from "./store";
import { chat } from ".";

export function JobCard({
  card,
  styles,
  scheme,
}: {
  readonly card: Handed;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const { jobs, stoppingJobs, clock } = useSyncExternalStore(
    chat.subscribe,
    chat.snapshot,
  );
  const palette = palettes[scheme];
  const now = going(
    card.job,
    jobs.get(card.job.id),
    clock,
    stoppingJobs.has(card.job.id),
  );

  const ran = ranOf(card.job, jobs.get(card.job.id));

  function open() {
    tick();
    chat.openJob(card.job.id);
  }

  function stop() {
    tick();
    chat.stopJob(card.job.id);
  }

  return (
    <Animated.View
      testID="job-card"
      style={[styles.job, card.fresh ? moving.entering : null]}
    >
      <Pressable
        testID="job"
        accessibilityRole="button"
        onPress={open}
        style={styles.jobOpen}
      >
        <View style={styles.jobMark}>
          <AgentMark
            agent={ran?.agent ?? null}
            size={ICON_SMALL}
            color={palette.muted}
          />
        </View>
        <View style={styles.jobWords}>
          <Text style={styles.jobTitle}>
            {keptTogether(card.job.title)}
            {ran === null ? null : (
              <Text testID="job-pc" style={styles.jobPc}>{`  ${ran.pc}`}</Text>
            )}
          </Text>
          <JobSaid
            testID="job-said"
            said={now.said}
            took={now.took}
            failed={now.ink === "danger"}
            styles={styles}
          />
        </View>
        <View style={styles.jobStopRoom} />
        <Ionicons name="chevron-forward" size={ICON} color={palette.muted} />
      </Pressable>
      {now.stoppable ? (
        <Pressable
          testID="job-stop"
          accessibilityRole="button"
          accessibilityLabel={words.jobStop}
          onPress={stop}
          style={styles.jobStop}
        >
          <Ionicons
            name="stop-circle-outline"
            size={ICON}
            color={palette.muted}
          />
        </Pressable>
      ) : null}
    </Animated.View>
  );
}
