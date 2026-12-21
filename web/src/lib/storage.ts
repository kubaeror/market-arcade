/** Safe, namespaced localStorage/sessionStorage wrappers (never throw). */

export function readJson<T>(key: string, fallback: T, storage: 'local' | 'session' = 'local'): T {
  try {
    const store = storage === 'local' ? window.localStorage : window.sessionStorage
    const raw = store.getItem(key)
    if (!raw) {
      return fallback
    }
    return JSON.parse(raw) as T
  } catch {
    return fallback
  }
}

export function writeJson(key: string, value: unknown, storage: 'local' | 'session' = 'local'): void {
  try {
    const store = storage === 'local' ? window.localStorage : window.sessionStorage
    store.setItem(key, JSON.stringify(value))
  } catch {
    // Storage can be unavailable (private mode, quota). UI degrades gracefully.
  }
}

export function removeKey(key: string, storage: 'local' | 'session' = 'local'): void {
  try {
    const store = storage === 'local' ? window.localStorage : window.sessionStorage
    store.removeItem(key)
  } catch {
    // Ignore.
  }
}

export function readString(key: string, storage: 'local' | 'session' = 'local'): string | null {
  try {
    const store = storage === 'local' ? window.localStorage : window.sessionStorage
    return store.getItem(key)
  } catch {
    return null
  }
}

export function writeString(
  key: string,
  value: string,
  storage: 'local' | 'session' = 'local',
): void {
  try {
    const store = storage === 'local' ? window.localStorage : window.sessionStorage
    store.setItem(key, value)
  } catch {
    // Ignore.
  }
}

export function removeString(key: string, storage: 'local' | 'session' = 'local'): void {
  try {
    const store = storage === 'local' ? window.localStorage : window.sessionStorage
    store.removeItem(key)
  } catch {
    // Ignore.
  }
}
