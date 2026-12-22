/**
 * Operator bearer key storage.
 *
 * The key is held in module-level memory for the current SPA/tab session by
 * default and is never written to localStorage, URLs, logs or the bundle.
 * Users may explicitly opt in to per-tab `sessionStorage` persistence
 * ("Remember in this tab"); without that opt-in marker the storage key is
 * ignored so legacy persisted values cannot silently reactivate access.
 */

import { readString, removeString, writeString } from './storage'

const OPERATOR_KEY_STORAGE = 'vault_operator_key'
const OPERATOR_KEY_REMEMBER = 'vault_operator_key_remember'

let memoryKey = ''

/** Returns the active operator key from memory (or explicit tab opt-in). */
export function getOperatorKey(): string {
  if (memoryKey) {
    return memoryKey
  }
  if (readString(OPERATOR_KEY_REMEMBER, 'session') === '1') {
    const remembered = readString(OPERATOR_KEY_STORAGE, 'session')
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
    writeString(OPERATOR_KEY_STORAGE, trimmed, 'session')
    writeString(OPERATOR_KEY_REMEMBER, '1', 'session')
  } else {
    removeString(OPERATOR_KEY_STORAGE, 'session')
    removeString(OPERATOR_KEY_REMEMBER, 'session')
  }
}

/** Clears the key from memory and from this tab's sessionStorage. */
export function clearOperatorKey(): void {
  memoryKey = ''
  removeString(OPERATOR_KEY_STORAGE, 'session')
  removeString(OPERATOR_KEY_REMEMBER, 'session')
}
