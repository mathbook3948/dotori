import { useIsFocused, useRouter } from "expo-router";
import type { ReactNode } from "react";
import { SafeAreaView, type Edge } from "react-native-safe-area-context";
import { SIDES, useWide } from "../room";
import { useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";
import { Away } from "./Veil";

const NONE: readonly Edge[] = [];

export function Frame({
  testID,
  edges,
  form = false,
  children,
}: {
  readonly testID: string;
  readonly edges: readonly Edge[];
  readonly form?: boolean;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  const router = useRouter();
  const wide = useWide();
  const front = useIsFocused();
  return (
    <SafeAreaView
      edges={wide ? SIDES : NONE}
      style={
        wide ? (front ? styles.frameWide : styles.frameUnder) : styles.frame
      }
    >
      {wide && !form ? (
        <Away
          testID="page-outside"
          label={words.close}
          onPress={() => router.back()}
        />
      ) : null}
      <SafeAreaView
        testID={testID}
        edges={
          wide
            ? edges.filter((edge) => edge === "top" || edge === "bottom")
            : edges
        }
        style={wide ? styles.card : styles.screen}
      >
        {children}
      </SafeAreaView>
    </SafeAreaView>
  );
}
