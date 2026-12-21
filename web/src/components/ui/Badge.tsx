import type { HTMLAttributes } from 'react'

import { cn } from '../../lib/cn'

export type BadgeTone =
  | 'neutral'
  | 'gold'
  | 'cyan'
  | 'profit'
  | 'loss'
  | 'warn'
  | 'info'
  | 'outline'
  | 'brand'
  | 'lavender'
  | 'mint'

const TONES: Record<BadgeTone, string> = {
  neutral: 'bg-white/6 text-text2 border-white/10',
  gold: 'bg-lavender/14 text-lavender border-lavender/25',
  cyan: 'bg-lavender-dim/12 text-lavender-dim border-lavender-dim/25',
  profit: 'bg-profit/14 text-profit border-profit/25',
  loss: 'bg-loss/14 text-loss border-loss/25',
  warn: 'bg-warn/14 text-warn border-warn/25',
  info: 'bg-lavender-dim/14 text-lavender-dim border-lavender-dim/25',
  outline: 'bg-transparent text-text2 border-line-strong',
  brand: 'bg-purple/18 text-lavender border-purple/40',
  lavender: 'bg-lavender/12 text-lavender border-lavender/25',
  mint: 'bg-mint/12 text-mint border-mint/30',
}

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  tone?: BadgeTone
  dot?: boolean
  mono?: boolean
}

export function Badge({ tone = 'neutral', dot = false, mono = false, className, children, ...rest }: BadgeProps) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] leading-4 font-medium whitespace-nowrap',
        TONES[tone],
        mono && 'num tracking-tight',
        className,
      )}
      {...rest}
    >
      {dot && <span className="size-1.5 rounded-full bg-current" aria-hidden />}
      {children}
    </span>
  )
}

export interface RarityPillProps {
  label: string
  color: string
  className?: string
}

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

/** Rarity badge using the catalog-supplied `#rrggbb` color (never color-only: text label included). */
export function RarityPill({ label, color, className }: RarityPillProps) {
  const textColor = readableAccentText(color)
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium whitespace-nowrap',
        className,
      )}
      style={{
        color: textColor,
        borderColor: `${color}44`,
        backgroundColor: `${color}1a`,
      }}
    >
      <span className="size-1.5 rounded-full" style={{ backgroundColor: color }} aria-hidden />
      {label}
    </span>
  )
}

export interface PillProps extends HTMLAttributes<HTMLSpanElement> {
  active?: boolean
}

export function Pill({ active = false, className, children, ...rest }: PillProps) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs whitespace-nowrap transition-colors',
        active
          ? 'border-lavender-dim/45 bg-lavender-dim/12 text-lavender'
          : 'border-line bg-white/4 text-text2 hover:border-line-strong hover:text-text',
        className,
      )}
      {...rest}
    >
      {children}
    </span>
  )
}
