/** WCAG-safe accent text color helpers for rarity pills. */

function parseHex(value: string): [number, number, number] | null {
  const match = /^#?([0-9a-f]{6})$/i.exec(value.trim())
  if (!match) {
    return null
  }
  const hex = match[1]
  return [parseInt(hex.slice(0, 2), 16), parseInt(hex.slice(2, 4), 16), parseInt(hex.slice(4, 6), 16)]
}

function channelToLinear(channel: number): number {
  const value = channel / 255
  return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
}

function relativeLuminance([r, g, b]: [number, number, number]): number {
  return 0.2126 * channelToLinear(r) + 0.7152 * channelToLinear(g) + 0.0722 * channelToLinear(b)
}

function contrastRatio(a: [number, number, number], b: [number, number, number]): number {
  const l1 = relativeLuminance(a)
  const l2 = relativeLuminance(b)
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05)
}

function toHex([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b].map((value) => Math.round(value).toString(16).padStart(2, '0')).join('')}`
}

const accentCache = new Map<string, string>()

/**
 * Catalog rarity colors are tuned for bars/glows, and a few (blue, magenta,
 * red) fall just below WCAG AA as small text on the dark pill tint. Lighten
 * only the foreground text until it reaches ≥4.6:1 against the pill background.
 */
export function readableAccentText(hex: string): string {
  const cached = accentCache.get(hex)
  if (cached) {
    return cached
  }
  const base = parseHex(hex)
  if (!base) {
    return hex
  }
  const surface: [number, number, number] = [0x28, 0x26, 0x33]
  const tint: [number, number, number] = [
    base[0] * 0.1 + surface[0] * 0.9,
    base[1] * 0.1 + surface[1] * 0.9,
    base[2] * 0.1 + surface[2] * 0.9,
  ]
  let candidate: [number, number, number] = [...base]
  for (let step = 0; step < 24; step += 1) {
    if (contrastRatio(candidate, tint) >= 4.6) {
      const result = toHex(candidate)
      accentCache.set(hex, result)
      return result
    }
    candidate = [
      candidate[0] + (255 - candidate[0]) * 0.12,
      candidate[1] + (255 - candidate[1]) * 0.12,
      candidate[2] + (255 - candidate[2]) * 0.12,
    ]
  }
  accentCache.set(hex, '#ffffff')
  return '#ffffff'
}

