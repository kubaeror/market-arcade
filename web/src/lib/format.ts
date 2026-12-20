/**
 * Shared USD formatting for the whole frontend (§1.4, §13.1): amounts always
 * render with cents and thousands separators, e.g. 123456 -> "$1,234.56".
 *
 * The engine stores and returns integer cents only; the browser never
 * computes prices — it only formats what the API returned.
 */

const usdFormatter = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})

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
