type Holder = { readonly types: unknown; readonly files: unknown };

function isHolder(value: unknown): value is Holder {
  return (
    typeof value === "object" &&
    value !== null &&
    "types" in value &&
    "files" in value
  );
}

function listed(value: unknown): readonly unknown[] {
  return typeof value === "object" && value !== null
    ? Array.from(Object.values(value))
    : [];
}

export function holdsFiles(holder: unknown): boolean {
  return isHolder(holder) && listed(holder.types).some((of) => of === "Files");
}

export function holdsText(holder: unknown): boolean {
  return (
    isHolder(holder) && listed(holder.types).some((of) => of === "text/plain")
  );
}

export function filesOf(holder: unknown): readonly File[] {
  return isHolder(holder)
    ? listed(holder.files).filter((file) => file instanceof File)
    : [];
}
