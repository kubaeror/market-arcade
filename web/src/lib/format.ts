/**
 * Shared formatting helpers (§1.4, §13.1). The browser never computes prices,
 * odds, balances or outcomes — it only formats integer cents/bps/micros
 * returned by the server. The only arithmetic here is unit presentation
 * (cents → dollars, basis points → percent, micros → float, ms → date).
 */

const usdFormatter = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})

const qtyFormatter = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })

/**
 * Formats an integer amount of cents as a USD string.
 *
 * @param cents Integer cents, e.g. `123456` for $1,234.56.
 * @returns `"$1,234.56"`, or `"—"` for non-finite input.
 */
export function formatUsd(cents: number): string {
  if (!Number.isFinite(cents)) {
    return '—'
  }
  return usdFormatter.format(cents / 100)
}

/** Formats cents with an explicit leading sign (`+$1.20` / `-$1.20`). */
export function formatSignedUsd(cents: number): string {
  if (!Number.isFinite(cents)) {
    return '—'
  }
  const sign = cents > 0 ? '+' : cents < 0 ? '-' : ''
  return `${sign}${usdFormatter.format(Math.abs(cents) / 100)}`
}

/**
 * Formats integer basis points as a percentage (`1250` → `+12.50%`).
 * `decimals` defaults to 2; when `trim` is true trailing zeros are removed
 * (`-4500` → `-45%`).
 */
export function formatPercentBps(
  bps: number,
  options: { signed?: boolean; decimals?: number; trim?: boolean } = {},
): string {
  if (!Number.isFinite(bps)) {
    return '—'
  }
  const { signed = true, decimals = 2, trim = false } = options
  const value = bps / 100
  const sign = signed ? (value > 0 ? '+' : value < 0 ? '-' : '') : value < 0 ? '-' : ''
  let body = Math.abs(value).toFixed(decimals)
  if (trim && body.includes('.')) {
    body = body.replace(/\.?0+$/, '')
  }
  return `${sign}${body}%`
}

/** Formats a discount percentage from bps (positive bps = cheaper). */
export function formatDiscountBps(bps: number): string {
  if (!Number.isFinite(bps)) {
    return '—'
  }
  return `-${Math.round(Math.abs(bps) / 100)}%`
}

/**
 * Parses a user-typed USD price string into integer cents, or `null` when
 * invalid. Accepts optional `$`, thousands commas and surrounding whitespace,
 * at most two decimal places, and strictly positive amounts (`0.01`+); rejects
 * zero/negative, scientific notation and extra decimals.
 */
export function parseUsdToCents(input: string): number | null {
  const cleaned = input.trim().replace(/[$,\s]/g, '')
  if (!/^\d+(\.\d{0,2})?$/.test(cleaned)) {
    return null
  }
  const [whole, fraction = ''] = cleaned.split('.')
  const cents = Number(whole) * 100 + Number((fraction + '00').slice(0, 2))
  if (!Number.isSafeInteger(cents) || cents <= 0) {
    return null
  }
  return cents
}

/** Formats cents as a plain signed dollar value without `$` (`12.34`, `-2.50`). */
export function centsToPlainDollar(cents: number | null | undefined): string {
  if (cents == null || !Number.isFinite(cents)) {
    return ''
  }
  return (cents / 100).toFixed(2)
}

/** Formats cents as a plain editable dollar input value (`12.34`). */
export function centsToInput(cents: number | null | undefined): string {
  return centsToPlainDollar(cents)
}

/** Formats a float stored in micro-units (0..1_000_000) with 4 decimals. */
export function formatFloatMicro(micro: number | null | undefined): string {
  if (micro == null || !Number.isFinite(micro)) {
    return '—'
  }
  return (micro / 1_000_000).toFixed(4)
}

/** Formats a rate stored in bps without a sign (`500` → `5.00%`). */
export function formatRateBps(bps: number, decimals = 2): string {
  if (!Number.isFinite(bps)) {
    return '—'
  }
  return `${(bps / 100).toFixed(decimals)}%`
}

/** Formats integer quantities with thousands separators. */
export function formatQty(qty: number | null | undefined): string {
  if (qty == null || !Number.isFinite(qty)) {
    return '—'
  }
  return qtyFormatter.format(qty)
}

const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

function pad2(value: number): string {
  return String(value).padStart(2, '0')
}

/** Formats an epoch-ms timestamp as `Mon, 12 Jan · 14:35` (UTC world clock). */
export function formatWorldTime(ms: number): string {
  if (!Number.isFinite(ms)) {
    return '—'
  }
  const date = new Date(ms)
  return `${WEEKDAYS[date.getUTCDay()]}, ${date.getUTCDate()} ${MONTHS[date.getUTCMonth()]} · ${pad2(date.getUTCHours())}:${pad2(date.getUTCMinutes())}`
}

/** Short world clock `14:35` (UTC). */
export function formatClock(ms: number): string {
  if (!Number.isFinite(ms)) {
    return '—'
  }
  const date = new Date(ms)
  return `${pad2(date.getUTCHours())}:${pad2(date.getUTCMinutes())}`
}

/** Formats an epoch-ms timestamp as a short UTC day label (`12 Jan`). */
export function formatWorldDate(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) {
    return '—'
  }
  const date = new Date(ms)
  return `${date.getUTCDate()} ${MONTHS[date.getUTCMonth()]}`
}

/** Formats real UTC timestamps (e.g. last played) as `12 Jan 2026, 14:35`. */
export function formatDateTime(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) {
    return '—'
  }
  const date = new Date(ms)
  return `${date.getUTCDate()} ${MONTHS[date.getUTCMonth()]} ${date.getUTCFullYear()}, ${pad2(date.getUTCHours())}:${pad2(date.getUTCMinutes())}`
}

/** Formats a duration in ms as a compact countdown (`1d 04h`, `02:13:09`). */
export function formatCountdown(ms: number): string {
  if (!Number.isFinite(ms)) {
    return '—'
  }
  if (ms <= 0) {
    return '00:00'
  }
  const totalSeconds = Math.floor(ms / 1000)
  const days = Math.floor(totalSeconds / 86_400)
  const hours = Math.floor((totalSeconds % 86_400) / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = totalSeconds % 60
  if (days > 0) {
    return `${days}d ${pad2(hours)}h`
  }
  if (hours > 0) {
    return `${pad2(hours)}:${pad2(minutes)}:${pad2(seconds)}`
  }
  return `${pad2(minutes)}:${pad2(seconds)}`
}

/** Formats a game-time duration for labels (`30m`, `6h`, `2d`). */
export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms)) {
    return '—'
  }
  const minutes = Math.round(ms / 60_000)
  if (minutes < 60) {
    return `${minutes}m`
  }
  const hours = minutes / 60
  if (hours < 48) {
    return `${Number.isInteger(hours) ? hours : hours.toFixed(1)}h`
  }
  const days = hours / 24
  return `${Number.isInteger(days) ? days : days.toFixed(1)}d`
}

/** Formats 1–2 uppercase initials from a display name. */
export function initialsFor(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean)
  if (parts.length === 0) {
    return '?'
  }
  return parts
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? '')
    .join('')
}

/** Formats an index value stored in micros (base 1000.00) with 2 decimals. */
export function formatIndexMicros(micros: number): string {
  if (!Number.isFinite(micros)) {
    return '—'
  }
  return (micros / 1_000_000).toLocaleString('en-US', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })
}

/** Title-cases a snake_case identifier (`big_print` → `Big print`). */
export function humanizeKey(value: string): string {
  const words = value.replace(/_/g, ' ').trim()
  return words.length === 0 ? '' : words[0].toUpperCase() + words.slice(1)
}

/** Picks the singular/plural noun for a count without a numeric prefix. */
export function pluralWord(count: number, singular: string, plural?: string): string {
  return Math.abs(count) === 1 ? singular : (plural ?? `${singular}s`)
}

/** Formats a count with its singular/plural noun (`1 item`, `2 items`). */
export function pluralize(count: number, singular: string, plural?: string): string {
  return `${formatQty(count)} ${pluralWord(count, singular, plural)}`
}
