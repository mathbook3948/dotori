import { useState } from "react";

export function useHover() {
  const [hovered, setHovered] = useState(false);
  return {
    hovered,
    enter: () => setHovered(true),
    leave: () => setHovered(false),
  };
}
