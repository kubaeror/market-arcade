import type { HTMLAttributes } from 'react'

import { cn } from '../../lib/cn'
import { readableAccentText } from './badgeUtils'

export type BadgeTone =
  | 'neutral'
  | 'lavender'
  | 'lavender-dim'
  | 'profit'
  | 'loss'
  | 'warn'
  | 'info'
  | 'outline'
  | 'brand'
  | 'mint'

const INFO_TONE = 'bg-lavender-dim/12 text-lavender-dim border-lavender-dim/25'
const BRAND_TONE = 'bg-lavender/14 text-lavender border-lavender/25'
const PROFIT_TONE = 'bg-profit/14 text-profit border-profit/25'

const TONES: Record<BadgeTone, string> = {
  neutral: 'bg-white/6 text-text2 border-white/10',
  lavender: BRAND_TONE,
  // Legacy alias kept for callers; resolves to the canonical info tone.
  'lavender-dim': INFO_TONE,
  profit: PROFIT_TONE,
  loss: 'bg-loss/14 text-loss border-loss/25',
  warn: 'bg-warn/14 text-warn border-warn/25',
  info: INFO_TONE,
  outline: 'bg-transparent text-text2 border-line-strong',
  // Legacy alias kept for callers; resolves to the canonical brand/lavender tone.
  brand: BRAND_TONE,
  // Legacy alias kept for callers; resolves to the canonical profit/mint tone.
  mint: PROFIT_TONE,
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
        'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-micro leading-4 font-medium whitespace-nowrap',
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

/** Rarity badge using the catalog-supplied `#rrggbb` color (never color-only: text label included). */
export function RarityPill({ label, color, className }: RarityPillProps) {
  const textColor = readableAccentText(color)
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-micro font-medium whitespace-nowrap',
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
