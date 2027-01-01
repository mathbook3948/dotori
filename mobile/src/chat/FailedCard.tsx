import { useRouter } from "expo-router";
import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { Icon } from "../page/Icon";
import { tick } from "../feel";
import type { Failure } from "../link/link";
import { useWide } from "../room";
import { settingFor } from "../settings/where";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { CardButton } from "./CardButton";
import { Fold } from "./Fold";
import { clockName } from "./days";
import { keptTogether } from "./keep";
import { LongText } from "./LongText";
import { ICON, ICON_SMALL, type Sheet } from "./look";
import { moving } from "./motion";
import type { Failed } from "./store";
import { useFirstRows } from "./useFirstRows";
import { chat } from ".";

const REASONS = {
  key: "failedKey",
  missing: "failedMissing",
  busy: "failedBusy",
  unreachable: "failedUnreachable",
  unfinished: "failedUnfinished",
  no_agent: "failedNoAgent",
  other: "failedOther",
} as const satisfies Readonly<Record<Failure, keyof typeof words>>;

const REASONS_HERE = {
  ...REASONS,
  key: "failedKeyHere",
  missing: "failedMissingHere",
  no_agent: "failedNoAgentHere",
} as const satisfies Readonly<Record<Failure, keyof typeof words>>;

export function FailedCard({
  card,
  last,
  styles,
  scheme,
}: {
  readonly card: Failed;
  readonly last: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [open, setOpen] = useState(false);
  const wide = useWide();
  if (!last || card.tried === "yes") {
    return (
      <View testID="failed-line" style={styles.failedLine}>
        <Mark scheme={scheme} />
        <Text style={styles.failedLineText}>{words.noAnswer}</Text>
        {wide && card.at > 0 ? (
          <Text style={styles.failedLineTime}>
            {`\u00b7 ${clockName(new Date(card.at))}`}
          </Text>
        ) : null}
      </View>
    );
  }

  const retrying = card.tried === "sent";

  function retry() {
    tick();
    chat.retry(card.id);
  }

  return (
    <Animated.View
      testID="failed"
      style={[styles.failed, card.fresh ? moving.entering : null]}
    >
      <View style={styles.failedHead}>
        <Mark scheme={scheme} />
        <Text style={styles.askTitle}>{words.noAnswer}</Text>
      </View>
      <Text style={styles.askValue}>
        {keptTogether(words[(wide ? REASONS_HERE : REASONS)[card.failure]])}
      </Text>
      <View style={styles.failedFoot}>
        {retrying ? (
          <Animated.View
            testID="retrying"
            accessibilityRole="progressbar"
            accessibilityLabel={words.thinking}
            style={[styles.dots, moving.breathing]}
          >
            <View style={styles.dot} />
            <View style={styles.dot} />
            <View style={styles.dot} />
          </Animated.View>
        ) : (
          <Remedies failure={card.failure} styles={styles} onRetry={retry} />
        )}
        {card.detail === "" ? null : (
          <Details
            open={open}
            styles={styles}
            scheme={scheme}
            onPress={() => setOpen(!open)}
          />
        )}
      </View>
      {open ? (
        <View style={styles.failedMore}>
          <View testID="failed-detail" style={styles.failedDetail}>
            <Detail text={card.detail} styles={styles} scheme={scheme} />
          </View>
        </View>
      ) : null}
    </Animated.View>
  );
}

function Remedies({
  failure,
  styles,
  onRetry,
}: {
  readonly failure: Failure;
  readonly styles: Sheet;
  readonly onRetry: () => void;
}) {
  const wide = useWide();
  const router = useRouter();
  const retries = failure !== "key";
  const sets = wide && (!retries || SET_RIGHT.has(failure));
  if (!retries && !sets) {
    return null;
  }
  return (
    <View style={styles.failedButtons}>
      {retries ? (
        <CardButton
          testID="retry"
          label={words.retry}
          look="retry"
          styles={styles}
          onPress={onRetry}
        />
      ) : null}
      {sets ? (
        <CardButton
          testID="failed-settings"
          label={words.openSettings}
          look={retries ? "settings" : "retry"}
          styles={styles}
          onPress={() => router.navigate(settingFor("model"))}
        />
      ) : null}
    </View>
  );
}

const SET_RIGHT: ReadonlySet<Failure> = new Set(["missing", "no_agent"]);

function Details({
  open,
  styles,
  scheme,
  onPress,
}: {
  readonly open: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onPress: () => void;
}) {
  if (useWide()) {
    return (
      <View>
        <Fold
          testID="failed-details"
          label={words.details}
          open={open}
          styles={styles}
          scheme={scheme}
          onPress={onPress}
        />
      </View>
    );
  }
  return (
    <Pressable
      testID="failed-details"
      accessibilityRole="button"
      accessibilityState={{ expanded: open }}
      onPress={onPress}
      style={styles.details}
    >
      <Text style={styles.askNote}>{words.details}</Text>
      <Icon
        name={open ? "chevron-up" : "chevron-down"}
        size={ICON}
        color={palettes[scheme].muted}
      />
    </Pressable>
  );
}

function Detail({
  text,
  styles,
  scheme,
}: {
  readonly text: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const firstRows = useFirstRows();
  const shown = firstRows(text);
  return shown === null ? (
    <Text selectable style={styles.outputText}>
      {text}
    </Text>
  ) : (
    <LongText
      title={words.details}
      text={text}
      shown={shown}
      look="outputText"
      styles={styles}
      scheme={scheme}
    />
  );
}

function Mark({ scheme }: { readonly scheme: Scheme }) {
  return (
    <Icon
      name="alert-circle-outline"
      size={ICON}
      wideSize={ICON_SMALL}
      color={palettes[scheme].danger}
    />
  );
}
