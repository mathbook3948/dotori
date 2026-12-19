interface Array<T> {
  findLast<S extends T>(
    predicate: (value: T, index: number, array: T[]) => value is S,
  ): S | undefined;
  findLast(
    predicate: (value: T, index: number, array: T[]) => unknown,
  ): T | undefined;
  findLastIndex(
    predicate: (value: T, index: number, array: T[]) => unknown,
  ): number;
}

interface ReadonlyArray<T> {
  findLast<S extends T>(
    predicate: (value: T, index: number, array: readonly T[]) => value is S,
  ): S | undefined;
  findLast(
    predicate: (value: T, index: number, array: readonly T[]) => unknown,
  ): T | undefined;
  findLastIndex(
    predicate: (value: T, index: number, array: readonly T[]) => unknown,
  ): number;
}

declare function atob(data: string): string;
declare function btoa(data: string): string;
