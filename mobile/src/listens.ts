export function listens(node: unknown): node is object {
  return (
    typeof node === "object" &&
    node !== null &&
    "addEventListener" in node &&
    typeof node.addEventListener === "function"
  );
}
