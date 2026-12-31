import { Ionicons } from "@expo/vector-icons";
import { SvgXml } from "react-native-svg";
import { icons } from "../icons.gen";
import { useWide } from "../room";
import { size as sizes } from "../theme";
import { ON_THE_PC, type Glyph } from "./glyphs";

export function Icon({
  name,
  size,
  wideSize = sizes["button-icon"],
  color,
}: {
  readonly name: Glyph;
  readonly size: number;
  readonly wideSize?: number;
  readonly color: string;
}) {
  const wide = useWide();
  const drawn = ON_THE_PC[name];
  if (wide && drawn !== undefined) {
    return (
      <SvgXml
        xml={icons[drawn]}
        width={wideSize}
        height={wideSize}
        color={color}
      />
    );
  }
  return <Ionicons name={name} size={wide ? wideSize : size} color={color} />;
}
