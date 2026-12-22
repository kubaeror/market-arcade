import { beforeEach, describe, expect, it, vi } from 'vitest'

async function loadOperatorKey() {
  return import('./operatorKey')
}

describe('operator key storage', () => {
  beforeEach(async () => {
    window.sessionStorage.clear()
    window.localStorage.clear()
    vi.resetModules()
    const mod = await loadOperatorKey()
    mod.clearOperatorKey()
  })

  it('keeps the key in memory by default without touching storage', async () => {
    const mod = await loadOperatorKey()
    mod.setOperatorKey('  operator-secret  ')
    expect(mod.getOperatorKey()).toBe('operator-secret')
    expect(window.sessionStorage.getItem('vault_operator_key')).toBeNull()
    expect(window.sessionStorage.getItem('vault_operator_key_remember')).toBeNull()
    expect(window.localStorage.length).toBe(0)
  })

  it('persists only with explicit per-tab opt-in and restores after module reload', async () => {
    const mod = await loadOperatorKey()
    mod.setOperatorKey('remembered-secret', true)
    expect(window.sessionStorage.getItem('vault_operator_key')).toBe('remembered-secret')
    expect(window.sessionStorage.getItem('vault_operator_key_remember')).toBe('1')
    expect(window.localStorage.length).toBe(0)

    vi.resetModules()
    const reloaded = await loadOperatorKey()
    expect(reloaded.getOperatorKey()).toBe('remembered-secret')

    reloaded.clearOperatorKey()
    expect(reloaded.getOperatorKey()).toBe('')
    expect(window.sessionStorage.getItem('vault_operator_key')).toBeNull()
  })

  it('opting out clears previously remembered sessionStorage data', async () => {
    const mod = await loadOperatorKey()
    mod.setOperatorKey('first-secret', true)
    mod.setOperatorKey('memory-only-secret', false)
    expect(mod.getOperatorKey()).toBe('memory-only-secret')
    expect(window.sessionStorage.getItem('vault_operator_key')).toBeNull()
    expect(window.sessionStorage.getItem('vault_operator_key_remember')).toBeNull()
  })

  it('ignores legacy persisted keys without an explicit opt-in marker', async () => {
    window.sessionStorage.setItem('vault_operator_key', 'legacy-secret')
    vi.resetModules()
    const mod = await loadOperatorKey()
    expect(mod.getOperatorKey()).toBe('')
    expect(window.localStorage.length).toBe(0)
  })

  it('does not overwrite an existing key with an empty draft', async () => {
    const mod = await loadOperatorKey()
    mod.setOperatorKey('kept-secret')
    mod.setOperatorKey('   ', true)
    expect(mod.getOperatorKey()).toBe('kept-secret')
    expect(window.sessionStorage.getItem('vault_operator_key')).toBeNull()
  })
})
