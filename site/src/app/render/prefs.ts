// Choices kept in localStorage: the fallback where none of `choices` is.

export function storedNumber<T extends number>(
  key: string,
  choices: readonly T[],
  fallback: T,
): T {
  const value = Number(localStorage.getItem(key)) as T;
  return choices.includes(value) ? value : fallback;
}

export function storedString<T extends string>(
  key: string,
  choices: readonly T[],
  fallback: T,
): T {
  const value = localStorage.getItem(key) as T | null;
  return value !== null && choices.includes(value) ? value : fallback;
}
