import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { going } from "./jobs";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, type Sheet } from "./look";
import { moving } from "./motion";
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
  const said = now.took === null ? now.said : `${now.said} (${now.took})`;

  function open() {
    tick();
    chat.openJob(card.job.id);
  }

  function stop() {
    tick();
    chat.stopJob(card.job.id);
  }

  return (
    <Animated.View style={[styles.job, moving.entering]}>
      <Pressable
        testID="job"
        accessibilityRole="button"
        onPress={open}
        style={styles.jobOpen}
      >
        <View style={styles.jobMark}>
          <Ionicons
            name="git-branch-outline"
            size={ICON_SMALL}
            color={palette.muted}
          />
        </View>
        <View style={styles.jobWords}>
          <Text style={styles.jobTitle}>{keptTogether(card.job.title)}</Text>
          <Text
            testID="job-said"
            style={now.ink === "danger" ? styles.jobFailed : styles.jobSaid}
          >
            {keptTogether(said)}
          </Text>
        </View>
        <Ionicons name="chevron-forward" size={ICON} color={palette.muted} />
      </Pressable>
      {now.stoppable ? (
        <View style={styles.jobActions}>
          <Pressable
            testID="job-stop"
            accessibilityRole="button"
            onPress={stop}
            style={styles.jobStopButton}
          >
            <Text style={styles.jobStopText}>{words.jobStop}</Text>
          </Pressable>
        </View>
      ) : null}
    </Animated.View>
  );
}
