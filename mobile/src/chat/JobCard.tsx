import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { Icon } from "../page/Icon";
import { tick } from "../feel";
import type { Job, JobRan } from "../link/link";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { going, ranOf, type Going } from "./jobs";
import { keptTogether } from "./keep";
import { ICON, ICON_SMALL, type Sheet } from "./look";
import { moving } from "./motion";
import { OnPc } from "./OnPc";
import { AgentMark } from "./AgentMark";
import { JobFold } from "./JobFold";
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
  const wide = useWide();
  const now = going(
    card.job,
    jobs.get(card.job.id),
    clock,
    stoppingJobs.has(card.job.id),
  );

  const ran = ranOf(card.job, jobs.get(card.job.id));

  function stop() {
    tick();
    chat.stopJob(card.job.id);
  }

  return (
    <Animated.View
      testID="job-card"
      style={[
        styles.job,
        wide ? styles.jobFold : null,
        card.fresh ? moving.entering : null,
      ]}
    >
      {wide ? (
        <JobFold
          job={card.job}
          now={jobs.get(card.job.id)}
          going={now}
          clock={clock}
          styles={styles}
          scheme={scheme}
          onStop={stop}
        />
      ) : (
        <Row
          job={card.job}
          ran={ran}
          going={now}
          styles={styles}
          scheme={scheme}
          onStop={stop}
        />
      )}
    </Animated.View>
  );
}

function Row({
  job,
  ran,
  going: now,
  styles,
  scheme,
  onStop,
}: {
  readonly job: Job;
  readonly ran: JobRan | null;
  readonly going: Going;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onStop: () => void;
}) {
  const palette = palettes[scheme];

  function open() {
    tick();
    chat.openJob(job.id);
  }

  return (
    <>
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
            {keptTogether(job.title)}
            <OnPc testID="job-pc" pc={ran?.pc} styles={styles} />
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
        <Icon name="chevron-forward" size={ICON} color={palette.muted} />
      </Pressable>
      {now.stoppable ? (
        <Pressable
          testID="job-stop"
          accessibilityRole="button"
          accessibilityLabel={words.jobStop}
          onPress={onStop}
          style={styles.jobStop}
        >
          <Icon name="stop-circle-outline" size={ICON} color={palette.muted} />
        </Pressable>
      ) : null}
    </>
  );
}
