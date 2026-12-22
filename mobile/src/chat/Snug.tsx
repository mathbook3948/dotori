import { useRef, useState, type ComponentRef, type ReactNode } from "react";
import {
  Platform,
  Text,
  useWindowDimensions,
  type TextLayoutEvent,
} from "react-native";
import { placed } from "../theme";
import { drawnText } from "./drawnText";
import { fitOf, type Drawn, type Fit } from "./fit";
import type { Sheet } from "./look";

const ON_IOS = Platform.OS === "ios";

export type Look = "owner" | "line" | "heading" | "item";

export function Snug({
  said,
  look,
  styles,
  testID,
  children,
}: {
  readonly said: string;
  readonly look: Look;
  readonly styles: Sheet;
  readonly testID?: string;
  readonly children: ReactNode;
}) {
  const { width, fontScale } = useWindowDimensions();
  const drawing = { id: `${String(width)}|${String(fontScale)}|${said}` };
  const key = drawing.id;
  const [fit, setFit] = useState<Fit | null>(null);
  const text = useRef<ComponentRef<typeof Text>>(null);
  const [probe, setProbe] = useState("");
  const [box, setBox] = useState("");
  const [under, setUnder] = useState(0);

  function fitted(drawn: readonly Drawn[]) {
    const next = fitOf(key, drawn);
    if (fit?.key !== key && next !== null) {
      setFit(next);
    }
  }

  function laidOut(event: TextLayoutEvent) {
    const lines = event.nativeEvent.lines;
    const last = lines.at(-1);
    setProbe(
      `n${String(lines.length)} b${String(Math.round(((last?.y ?? 0) + (last?.height ?? 0)) * 10) / 10)} w${String(Math.round(Math.max(...lines.map((line) => line.width)) * 10) / 10)} f${String(fit?.widest ?? 0)}`,
    );
    fitted(
      event.nativeEvent.lines.map((line) => ({
        left: line.x,
        top: line.y,
        width: line.width,
      })),
    );
  }

  const read = [
    probe,
    box,
    `F${String(fit?.key === key ? fit.widest : 0)}`,
  ].join(" ");
  return (
    <>
      <Text
        key={drawing.id}
        ref={text}
        testID={testID}
        lineBreakStrategyIOS="hangul-word"
        style={[
          look === "owner"
            ? styles.ownerText
            : look === "heading"
              ? styles.heading
              : look === "item"
                ? styles.itemText
                : styles.lineText,
          fit?.key === key ? placed({ maxWidth: fit.widest }) : null,
        ]}
        onTextLayout={laidOut}
        onLayout={(event) => {
          setBox(
            `h${String(Math.round(event.nativeEvent.layout.height * 10) / 10)} W${String(Math.round(event.nativeEvent.layout.width * 10) / 10)}`,
          );
          setUnder(
            event.nativeEvent.layout.y + event.nativeEvent.layout.height,
          );
          fitted(drawnText(text.current));
        }}
      >
        {children}
      </Text>
      {ON_IOS ? (
        <Text style={[styles.probeSpot, placed({ top: under })]}>{read}</Text>
      ) : null}
    </>
  );
}
