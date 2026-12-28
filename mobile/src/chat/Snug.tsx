import { useRef, useState, type ComponentRef, type ReactNode } from "react";
import { Text, useWindowDimensions, type TextLayoutEvent } from "react-native";
import { placed } from "../theme";
import { drawnText } from "./drawnText";
import { fitOf, type Drawn, type Fit } from "./fit";
import type { Sheet } from "./look";

export function Snug({
  said,
  styles,
  testID,
  children,
}: {
  readonly said: string;
  readonly styles: Sheet;
  readonly testID?: string;
  readonly children: ReactNode;
}) {
  const { width, fontScale } = useWindowDimensions();
  const drawing = { id: `${String(width)}|${String(fontScale)}|${said}` };
  const key = drawing.id;
  const [fit, setFit] = useState<Fit | null>(null);
  const text = useRef<ComponentRef<typeof Text>>(null);

  function fitted(drawn: readonly Drawn[]) {
    const next = fitOf(key, drawn);
    if (fit?.key !== key && next !== null) {
      setFit(next);
    }
  }

  function laidOut(event: TextLayoutEvent) {
    fitted(
      event.nativeEvent.lines.map((line) => ({
        left: line.x,
        top: line.y,
        width: line.width,
      })),
    );
  }

  return (
    <Text
      key={drawing.id}
      ref={text}
      testID={testID}
      lineBreakStrategyIOS="hangul-word"
      style={[
        styles.ownerText,
        fit?.key === key ? placed({ maxWidth: fit.widest }) : null,
      ]}
      onTextLayout={laidOut}
      onLayout={() => fitted(drawnText(text.current))}
    >
      {children}
    </Text>
  );
}
