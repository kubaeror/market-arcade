/**
 * Shared per-platform trade-lock helpers.
 *
 * Platform 1 is the Market order book; Platform 2 is VAULT730 and every
 * other venue (Vault sell/buyback, Trade/Exchange/OTC, Shop, Quiet, Lots,
 * Wanted, Credit, rewards, containers, trade-up, Armory and Games).
 * `lock_scope = market` blocks Market only, `non_market` blocks Platform 2
 * only and legacy `both` blocks both. Expired locks are inert.
 */

import { formatCountdown, formatWorldTime } from './format'

export type LockPlatform = 'market' | 'non_market'
export type LockScopeKey = 'market' | 'non_market' | 'both'

export interface LockableFields {
  locked?: boolean | null
  locked_market?: boolean | null
  locked_non_market?: boolean | null
  /** CamelCase aliases used by presentation view models (e.g. SellCandidate). */
  lockedMarket?: boolean | null
  lockedNonMarket?: boolean | null
  lock_scope?: string | null
  lock_kind?: string | null
  unlock_at_ms?: number | null
  unlockAtMs?: number | null
  status?: string | null
  escrow_order_id?: string | null
}

export interface PlatformLockState {
  market: boolean
  nonMarket: boolean
  any: boolean
  scope: LockScopeKey | null
  unlockAtMs: number | null
  remainingMs: number | null
  lockKind: string | null
  expired: boolean
}

export function normalizeLockScope(raw: string | null | undefined): LockScopeKey | null {
  const value = (raw ?? '').trim().toLowerCase()
  if (value === 'market' || value === 'non_market' || value === 'both') {
    return value
  }
  return null
}

export function platformLabel(platform: LockPlatform): string {
  return platform === 'market' ? 'Market' : 'Vault/Trade'
}

export function lockScopePlatformLabel(scope: LockScopeKey | null): string {
  switch (scope) {
    case 'market':
      return 'Market'
    case 'non_market':
      return 'Vault/Trade'
    case 'both':
      return 'Market and Vault/Trade'
    default:
      return ''
  }
}

function formatRemainingMs(remaining: number): string {
  if (!Number.isFinite(remaining) || remaining <= 0) {
    return ''
  }
  const minutes = Math.ceil(remaining / 60_000)
  if (minutes < 60) {
    return `${minutes} min`
  }
  const hours = Math.ceil(remaining / 3_600_000)
  if (hours < 48) {
    return `${hours}h`
  }
  const days = Math.ceil(remaining / 86_400_000)
  return `${days} days`
}

/** Compact remaining duration (`42 min`, `14h`, `2 days`) or empty when expired/unknown. */
export function formatLockRemaining(
  unlockAtMs: number | null | undefined,
  nowMs: number,
): string {
  if (unlockAtMs == null || !Number.isFinite(unlockAtMs)) {
    return ''
  }
  return formatRemainingMs(unlockAtMs - nowMs)
}

/** Resolves active per-platform lock state with legacy `locked` fallback. */
export function lockStateFor(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): PlatformLockState {
  const empty: PlatformLockState = {
    market: false,
    nonMarket: false,
    any: false,
    scope: null,
    unlockAtMs: null,
    remainingMs: null,
    lockKind: null,
    expired: false,
  }
  if (!item) {
    return empty
  }
  const unlockRaw =
    typeof item.unlock_at_ms === 'number' && Number.isFinite(item.unlock_at_ms)
      ? item.unlock_at_ms
      : typeof item.unlockAtMs === 'number' && Number.isFinite(item.unlockAtMs)
        ? item.unlockAtMs
        : null
  const unlockAtMs = unlockRaw
  const now = typeof nowMs === 'number' && Number.isFinite(nowMs) && nowMs > 0 ? nowMs : null
  const expired = unlockAtMs != null && now != null && unlockAtMs <= now
  const storedScope = normalizeLockScope(item.lock_scope)
  const legacyLocked =
    item.locked === true || (item.locked == null && item.status === 'locked')
  const marketFlag =
    typeof item.locked_market === 'boolean'
      ? item.locked_market
      : typeof item.lockedMarket === 'boolean'
        ? item.lockedMarket
        : null
  const nonMarketFlag =
    typeof item.locked_non_market === 'boolean'
      ? item.locked_non_market
      : typeof item.lockedNonMarket === 'boolean'
        ? item.lockedNonMarket
        : null
  const hasPlatformFlags = marketFlag != null || nonMarketFlag != null
  let market = false
  let nonMarket = false
  if (hasPlatformFlags) {
    market =
      marketFlag != null
        ? marketFlag
        : legacyLocked && (storedScope == null || storedScope === 'market' || storedScope === 'both')
    nonMarket =
      nonMarketFlag != null
        ? nonMarketFlag
        : legacyLocked &&
          (storedScope == null || storedScope === 'non_market' || storedScope === 'both')
  } else if (legacyLocked) {
    market = storedScope == null || storedScope === 'market' || storedScope === 'both'
    nonMarket = storedScope == null || storedScope === 'non_market' || storedScope === 'both'
  }
  if (expired) {
    market = false
    nonMarket = false
  }
  const any = market || nonMarket
  const remainingMs =
    unlockAtMs != null && now != null && unlockAtMs > now ? unlockAtMs - now : null
  return {
    market,
    nonMarket,
    any,
    scope: any ? (market && nonMarket ? 'both' : market ? 'market' : 'non_market') : null,
    unlockAtMs,
    remainingMs,
    lockKind: any ? (item.lock_kind ?? null) : null,
    expired,
  }
}

export function isLockedForMarket(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): boolean {
  return lockStateFor(item, nowMs).market
}

export function isLockedForNonMarket(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): boolean {
  return lockStateFor(item, nowMs).nonMarket
}

export function isLockedOnAnyPlatform(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): boolean {
  return lockStateFor(item, nowMs).any
}

/** Listed in an open order or held in escrow (not tradeable at any venue). */
export function isListedOrEscrowed(item: LockableFields | null | undefined): boolean {
  if (!item) {
    return false
  }
  return item.status === 'listed' || item.escrow_order_id != null
}

/**
 * Whether the item can be traded/acted on for `platform` right now.
 * Uses per-platform lock flags plus listed/escrow state — never the legacy
 * any-lock derived `status` because a lock on the opposite platform leaves
 * this platform available.
 */
export function isAvailableForPlatform(
  item: LockableFields | null | undefined,
  platform: LockPlatform,
  nowMs?: number | null,
): boolean {
  if (!item || isListedOrEscrowed(item)) {
    return false
  }
  return platform === 'market'
    ? !isLockedForMarket(item, nowMs)
    : !isLockedForNonMarket(item, nowMs)
}

export function isAvailableForMarket(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): boolean {
  return isAvailableForPlatform(item, 'market', nowMs)
}

export function isAvailableForNonMarket(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): boolean {
  return isAvailableForPlatform(item, 'non_market', nowMs)
}

export function lockPrefixForItem(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): string {
  const state = lockStateFor(item, nowMs)
  if (!state.any) {
    return 'Locked'
  }
  return lockPrefix(state)
}

function lockPrefix(state: PlatformLockState): string {
  if (state.scope === 'market') {
    return 'Locked on Market'
  }
  if (state.scope === 'non_market') {
    return 'Locked on Vault/Trade'
  }
  return 'Locked'
}

function lockEffect(state: PlatformLockState): string {
  if (state.scope === 'market') {
    return 'Market actions are disabled until it expires; Vault/Trade actions remain available.'
  }
  if (state.scope === 'non_market') {
    return 'Vault/Trade actions are disabled until it expires; Market actions remain available.'
  }
  return 'Market and Vault/Trade actions are disabled until it expires.'
}

/** Compact badge copy: `Locked on Market · 42 min` / `Locked · 42 min`. */
export function lockShortLabel(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): string | null {
  const state = lockStateFor(item, nowMs)
  if (!state.any) {
    return null
  }
  const prefix = lockPrefix(state)
  const remaining = state.remainingMs != null ? formatRemainingMs(state.remainingMs) : ''
  return remaining ? `${prefix} · ${remaining}` : prefix
}

/** Full badge copy: `Locked on Market until <world time>` / `Locked until …`. */
export function lockFullLabel(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): string | null {
  const state = lockStateFor(item, nowMs)
  if (!state.any) {
    return null
  }
  const prefix = lockPrefix(state)
  if (state.unlockAtMs != null) {
    return `${prefix} until ${formatWorldTime(state.unlockAtMs)}`
  }
  return prefix
}

/** Detail label with full unlock time and remaining duration. */
export function lockStatusLabel(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): string | null {
  const state = lockStateFor(item, nowMs)
  if (!state.any) {
    return null
  }
  const prefix = lockPrefix(state)
  if (state.unlockAtMs == null) {
    return prefix
  }
  const remaining = state.remainingMs != null ? formatRemainingMs(state.remainingMs) : ''
  return `${prefix} until ${formatWorldTime(state.unlockAtMs)}${remaining ? ` (${remaining})` : ''}`
}

/** Accessible description of the active lock and its platform effect. */
export function lockAriaLabel(
  item: LockableFields | null | undefined,
  nowMs?: number | null,
): string | null {
  const state = lockStateFor(item, nowMs)
  if (!state.any) {
    return null
  }
  const full = lockFullLabel(item, nowMs) ?? lockPrefix(state)
  const remaining = state.remainingMs != null ? formatRemainingMs(state.remainingMs) : ''
  return `${full}${remaining ? ` (${remaining})` : ''} — ${lockEffect(state)}`
}

/** Reason copy when an action on `platform` is blocked; null when allowed. */
export function lockBlockedReason(
  item: LockableFields | null | undefined,
  platform: LockPlatform,
  nowMs?: number | null,
): string | null {
  const state = lockStateFor(item, nowMs)
  const blocked = platform === 'market' ? state.market : state.nonMarket
  if (!blocked) {
    return null
  }
  return lockFullLabel(item, nowMs) ?? `Locked on ${platformLabel(platform)}`
}

/** Formats an unlock timestamp as compact remaining text (for countdowns). */
export function lockCountdown(
  unlockAtMs: number | null | undefined,
  nowMs?: number | null,
): string {
  if (unlockAtMs == null) {
    return ''
  }
  if (typeof nowMs === 'number' && nowMs > 0) {
    const remaining = unlockAtMs - nowMs
    if (remaining <= 0) {
      return ''
    }
    return formatLockRemaining(unlockAtMs, nowMs)
  }
  return formatWorldTime(unlockAtMs)
}

/** Countdown in `mm:ss` style for compact inline badges. */
export function lockPreciseCountdown(
  unlockAtMs: number | null | undefined,
  nowMs?: number | null,
): string {
  if (unlockAtMs == null) {
    return ''
  }
  if (typeof nowMs === 'number' && nowMs > 0) {
    const remaining = unlockAtMs - nowMs
    return remaining > 0 ? formatCountdown(remaining) : ''
  }
  return formatWorldTime(unlockAtMs)
}

/**
 * Platform-aware copy for typed `item_locked` API errors (uses the optional
 * `lock_scope`/`unlock_at_ms` extras, falling back to the attempted platform).
 */
export function lockErrorMessage(
  error: unknown,
  platform?: LockPlatform,
  nowMs?: number | null,
): string | null {
  if (!error || typeof error !== 'object') {
    return null
  }
  const record = error as {
    code?: unknown
    details?: Record<string, unknown>
    extra?: <T>(key: string) => T | undefined
  }
  if (record.code !== 'item_locked') {
    return null
  }
  const details = record.details ?? {}
  const scopeRaw =
    typeof details.lock_scope === 'string'
      ? details.lock_scope
      : typeof record.extra === 'function'
        ? record.extra<string>('lock_scope')
        : undefined
  const scope = normalizeLockScope(scopeRaw)
  const unlockRaw =
    typeof details.unlock_at_ms === 'number'
      ? details.unlock_at_ms
      : typeof record.extra === 'function'
        ? record.extra<number>('unlock_at_ms')
        : undefined
  const label = scope
    ? lockScopePlatformLabel(scope)
    : platform
      ? platformLabel(platform)
      : null
  if (!label) {
    return 'This item is locked until its trade lock expires.'
  }
  if (typeof unlockRaw === 'number' && Number.isFinite(unlockRaw)) {
    const remaining =
      typeof nowMs === 'number' && nowMs > 0 ? lockCountdown(unlockRaw, nowMs) : ''
    const until = `until ${formatWorldTime(unlockRaw)}`
    return `This item is locked on ${label} ${until}${remaining ? ` (${remaining})` : ''}. It unlocks automatically.`
  }
  return `This item is locked on ${label}. It unlocks automatically when the lock expires.`
}
