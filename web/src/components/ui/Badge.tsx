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

const TONES: Record<BadgeTone, string> = {
  neutral: 'bg-white/6 text-text2 border-white/8',
  gold: 'bg-gold/14 text-gold border-gold/25',
  cyan: 'bg-cyan/14 text-cyan border-cyan/25',
  profit: 'bg-profit/14 text-profit border-profit/25',
  loss: 'bg-loss/14 text-loss border-loss/25',
  warn: 'bg-warn/14 text-warn border-warn/25',
  info: 'bg-info/14 text-info border-info/25',
  outline: 'bg-transparent text-text2 border-line-strong',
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

/** Rarity badge using the catalog-supplied `#rrggbb` color (never color-only: text label included). */
export function RarityPill({ label, color, className }: RarityPillProps) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium whitespace-nowrap',
        className,
      )}
      style={{
        color,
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
          ? 'border-gold/40 bg-gold/12 text-gold'
          : 'border-line bg-white/4 text-text2 hover:border-line-strong hover:text-text',
        className,
      )}
      {...rest}
    >
      {children}
    </span>
  )
}
