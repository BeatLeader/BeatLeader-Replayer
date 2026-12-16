// A user setting as stored, read before the settings load: undefined when unset or unreadable.
export function storedSetting(key: string): unknown {
  try {
    return (JSON.parse(localStorage.getItem("settings")!) || {})[key];
  } catch {
    return undefined;
  }
}
