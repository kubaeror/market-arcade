/**
 * Operator bearer key storage.
 *
 * The key is held in module-level memory for the current SPA/tab session by
 * default and is never written to localStorage, URLs, logs or the bundle.
 * Users may explicitly opt in to per-tab `sessionStorage` persistence
 * ("Remember in this tab"); without that opt-in marker the storage key is
 * ignored so legacy persisted values cannot silently reactivate access.
 */

import { STORAGE_KEYS, readString, removeString, writeString } from './storage'

let memoryKey = ''

/** Returns the active operator key from memory (or explicit tab opt-in). */
export function getOperatorKey(): string {
  if (memoryKey) {
    return memoryKey
  }
  if (readString(STORAGE_KEYS.operatorKeyRemember, 'session') === '1') {
    const remembered = readString(STORAGE_KEYS.operatorKey, 'session')
    if (remembered) {
      memoryKey = remembered
      return remembered
    }
  }
  return ''
}

/**
 * Stores the operator key in memory. Only when `rememberInTab` is true is it
 * also written to sessionStorage with an explicit opt-in marker so it survives
 * a reload of this tab and clears when the tab closes.
 */
export function setOperatorKey(key: string, rememberInTab = false): void {
  const trimmed = key.trim()
  if (!trimmed) {
    return
  }
  memoryKey = trimmed
  if (rememberInTab) {
    writeString(STORAGE_KEYS.operatorKey, trimmed, 'session')
    writeString(STORAGE_KEYS.operatorKeyRemember, '1', 'session')
  } else {
    removeString(STORAGE_KEYS.operatorKey, 'session')
    removeString(STORAGE_KEYS.operatorKeyRemember, 'session')
  }
}

/** Clears the key from memory and from this tab's sessionStorage. */
export function clearOperatorKey(): void {
  memoryKey = ''
  removeString(STORAGE_KEYS.operatorKey, 'session')
  removeString(STORAGE_KEYS.operatorKeyRemember, 'session')
}
