const NOT_IN_A_NAME = /[\p{Cc}/\\:*?"<>|%#]/gu;

export function plainName(name: string): string {
  const plain = name.replace(NOT_IN_A_NAME, "_").replace(/^\.+/u, "_");
  return plain === "" ? "_" : plain;
}
