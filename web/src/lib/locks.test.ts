import { describe, expect, it } from 'vitest'

import { ApiError, errorMessage, formatApiError } from '../api/client'
import {
  isAvailableForMarket,
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedForMarket,
  isLockedForNonMarket,
  lockAriaLabel,
  lockBlockedReason,
  lockErrorMessage,
  lockFullLabel,
  lockShortLabel,
  lockStateFor,
  lockStatusLabel,
  lockScopePlatformLabel,
  normalizeLockScope,
  platformLabel,
} from './locks'

const NOW = 1_766_210_000_000
const UNLOCK = NOW + 42 * 60_000

describe('platform-scoped lock state', () => {
  it('derives Market-only, Vault/Trade-only and legacy-both state from flags or lock_scope', () => {
    const market = lockStateFor(
      {
        locked: true,
        lock_scope: 'market',
        locked_market: true,
        locked_non_market: false,
        unlock_at_ms: UNLOCK,
        lock_kind: 'purchase',
      },
      NOW,
    )
    expect(market).toMatchObject({
      market: true,
      nonMarket: false,
      any: true,
      scope: 'market',
      remainingMs: 42 * 60_000,
      lockKind: 'purchase',
      expired: false,
    })

    const nonMarket = lockStateFor(
      {
        locked: true,
        lock_scope: 'non_market',
        locked_market: false,
        locked_non_market: true,
        unlock_at_ms: UNLOCK,
      },
      NOW,
    )
    expect(nonMarket).toMatchObject({ market: false, nonMarket: true, scope: 'non_market' })

    // Legacy/mocked data without per-platform flags falls back to `locked`
    // plus optional lock_scope (missing scope = Both).
    const legacy = lockStateFor({ locked: true, unlock_at_ms: UNLOCK }, NOW)
    expect(legacy).toMatchObject({ market: true, nonMarket: true, scope: 'both' })
    expect(lockStateFor({ locked: true, lock_scope: 'market' }, NOW)).toMatchObject({
      market: true,
      nonMarket: false,
    })
    expect(lockStateFor({ locked: false, lock_scope: 'both' }, NOW).any).toBe(false)
    expect(lockStateFor({ locked: false, lock_scope: 'non_market' }, NOW).any).toBe(false)
  })

  it('treats expired locks as inert even when stale flags remain set', () => {
    const expired = {
      locked: true,
      lock_scope: 'both',
      locked_market: true,
      locked_non_market: true,
      unlock_at_ms: NOW - 1,
    }
    expect(lockStateFor(expired, NOW)).toMatchObject({
      market: false,
      nonMarket: false,
      any: false,
      scope: null,
      expired: true,
    })
    expect(isLockedForMarket(expired, NOW)).toBe(false)
    expect(isLockedForNonMarket(expired, NOW)).toBe(false)
    expect(isLockedForNonMarket(expired, NOW - 10)).toBe(true)
    expect(lockShortLabel(expired, NOW)).toBeNull()
    expect(lockFullLabel(expired, NOW)).toBeNull()
    expect(lockAriaLabel(expired, NOW)).toBeNull()
  })

  it('applies same-platform availability rules and keeps listed/escrowed blocked', () => {
    const marketLocked = {
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      status: 'locked',
      unlock_at_ms: UNLOCK,
    }
    expect(isAvailableForMarket(marketLocked, NOW)).toBe(false)
    expect(isAvailableForNonMarket(marketLocked, NOW)).toBe(true)

    const nonMarketLocked = {
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      status: 'locked',
      unlock_at_ms: UNLOCK,
    }
    expect(isAvailableForMarket(nonMarketLocked, NOW)).toBe(true)
    expect(isAvailableForNonMarket(nonMarketLocked, NOW)).toBe(false)

    const legacy = { locked: true, unlock_at_ms: UNLOCK, status: 'locked' }
    expect(isAvailableForMarket(legacy, NOW)).toBe(false)
    expect(isAvailableForNonMarket(legacy, NOW)).toBe(false)

    // Legacy derived `status: 'locked'` alone must not block the opposite
    // platform when per-platform flags say the platform is available.
    const marketLockedStatusOnly = {
      ...marketLocked,
      locked_non_market: false,
    }
    expect(isAvailableForNonMarket(marketLockedStatusOnly, NOW)).toBe(true)

    const listed = { locked: false, status: 'listed' }
    expect(isListedOrEscrowed(listed)).toBe(true)
    expect(isAvailableForMarket(listed, NOW)).toBe(false)
    expect(isAvailableForNonMarket(listed, NOW)).toBe(false)
    const escrowed = { locked: false, escrow_order_id: 'ord_1' }
    expect(isListedOrEscrowed(escrowed)).toBe(true)
    expect(isAvailableForNonMarket(escrowed, NOW)).toBe(false)
  })

  it('formats per-platform labels, countdowns and accessible effect copy', () => {
    const market = {
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: UNLOCK,
    }
    expect(lockShortLabel(market, NOW)).toBe('Locked on Market · 42 min')
    expect(lockFullLabel(market, NOW)).toMatch(/^Locked on Market until /)
    expect(lockStatusLabel(market, NOW)).toMatch(/^Locked on Market until .* \(42 min\)$/)
    expect(lockAriaLabel(market, NOW)).toContain('Market actions are disabled')
    expect(lockAriaLabel(market, NOW)).toContain('Vault/Trade actions remain available')
    expect(lockBlockedReason(market, 'market', NOW)).toMatch(/^Locked on Market until /)
    expect(lockBlockedReason(market, 'non_market', NOW)).toBeNull()

    const nonMarket = {
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: UNLOCK,
    }
    expect(lockShortLabel(nonMarket, NOW)).toBe('Locked on Vault/Trade · 42 min')
    expect(lockFullLabel(nonMarket, NOW)).toMatch(/^Locked on Vault\/Trade until /)
    expect(lockAriaLabel(nonMarket, NOW)).toContain('Vault/Trade actions are disabled')
    expect(lockBlockedReason(nonMarket, 'market', NOW)).toBeNull()
    expect(lockBlockedReason(nonMarket, 'non_market', NOW)).toMatch(/^Locked on Vault\/Trade/)

    const legacy = { locked: true, unlock_at_ms: UNLOCK }
    expect(lockShortLabel(legacy, NOW)).toBe('Locked · 42 min')
    expect(lockFullLabel(legacy, NOW)).toMatch(/^Locked until /)
    expect(lockAriaLabel(legacy, NOW)).toContain('Market and Vault/Trade actions are disabled')

    expect(lockShortLabel({ locked: true }, 0)).toBe('Locked')
    expect(normalizeLockScope('NON_MARKET')).toBe('non_market')
    expect(normalizeLockScope('unknown')).toBeNull()
    expect(platformLabel('market')).toBe('Market')
    expect(platformLabel('non_market')).toBe('Vault/Trade')
    expect(lockScopePlatformLabel('both')).toBe('Market and Vault/Trade')
  })

  it('maps typed item_locked errors with platform scope extras and fallback copy', () => {
    const scoped = new ApiError(400, 'item_locked', 'item is locked', {
      item_id: 'inst_1',
      unlock_at_ms: UNLOCK,
      lock_scope: 'non_market',
    })
    expect(lockErrorMessage(scoped, undefined, NOW)).toContain('locked on Vault/Trade until')
    expect(lockErrorMessage(scoped, undefined, NOW)).toContain('42 min')
    expect(errorMessage(scoped)).toContain('locked on Vault/Trade')
    expect(formatApiError(scoped)).toContain('locked on Vault/Trade')

    const marketScoped = new ApiError(400, 'item_locked', 'item is locked', {
      lock_scope: 'market',
      unlock_at_ms: UNLOCK,
    })
    expect(lockErrorMessage(marketScoped, undefined, NOW)).toContain('locked on Market until')
    expect(lockErrorMessage(marketScoped, undefined, NOW)).toContain('(42 min)')

    const legacyScoped = new ApiError(400, 'item_locked', 'item is locked', {
      lock_scope: 'both',
      unlock_at_ms: UNLOCK,
    })
    expect(lockErrorMessage(legacyScoped)).toContain('locked on Market and Vault/Trade')

    const noExtras = new ApiError(400, 'item_locked', 'item is locked')
    expect(lockErrorMessage(noExtras, 'market')).toBe(
      'This item is locked on Market. It unlocks automatically when the lock expires.',
    )
    expect(lockErrorMessage(noExtras)).toBe(
      'This item is locked until its trade lock expires.',
    )
    expect(lockErrorMessage(new ApiError(400, 'other', 'nope'))).toBeNull()
  })
})
