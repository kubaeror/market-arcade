import type { HTMLAttributes, ReactNode } from 'react'
import { CheckCircle2, Clock3, TriangleAlert } from 'lucide-react'

import { exchangePreviewDecisionMeta } from '../../lib/exchange'
import { Badge, type BadgeProps, type BadgeTone } from './Badge'

export type StatusTone = 'neutral' | 'positive' | 'negative' | 'warning' | 'info' | 'brand'

/** Central semantic -> Badge tone mapping (single source for status semantics). */
const STATUS_TONE_TO_BADGE: Record<StatusTone, BadgeTone> = {
  neutral: 'neutral',
  positive: 'profit',
  negative: 'loss',
  warning: 'warn',
  info: 'lavender-dim',
  brand: 'brand',
}

export interface StatusBadgeProps extends Omit<HTMLAttributes<HTMLSpanElement>, 'children'> {
  tone?: StatusTone
  dot?: boolean
  children: ReactNode
  className?: string
}

/** Semantic status badge used for order/offer/campaign state copy. */
export function StatusBadge({ tone = 'neutral', dot, children, ...rest }: StatusBadgeProps) {
  const badgeTone = STATUS_TONE_TO_BADGE[tone]
  return (
    <Badge tone={badgeTone} dot={dot} {...(rest as BadgeProps)}>
      {children}
    </Badge>
  )
}

export type DecisionTone = 'profit' | 'warn' | 'loss' | 'info'

const DECISION_CLASSES: Record<DecisionTone, string> = {
  profit: 'border-profit/35 bg-profit/8 text-profit',
  warn: 'border-warn/35 bg-warn/10 text-warn',
  loss: 'border-loss/35 bg-loss/8 text-loss',
  info: 'border-info/35 bg-info/8 text-info',
}

const DECISION_TEXT: Record<DecisionTone, string> = {
  profit: 'text-profit',
  warn: 'text-warn',
  loss: 'text-loss',
  info: 'text-info',
}

export interface DecisionBadgeProps {
  decision: string
  /** Render the full bordered summary block with note (Exchange summary). */
  block?: boolean
  className?: string
  children?: ReactNode
}

/**
 * Single exchange decision tone mapping: accept=profit, counter=warn,
 * decline=loss, manual=info. TradeOfferBar and ExchangeSummary render the
 * same state with the same amber/lavender semantics.
 */
export function DecisionBadge({ decision, block = false, className, children }: DecisionBadgeProps) {
  const meta = exchangePreviewDecisionMeta(decision)
  const tone = meta.tone as DecisionTone
  if (!block) {
    return (
      <span data-decision-tone={tone} className={`${DECISION_TEXT[tone]} font-semibold`}>
        {meta.label}
      </span>
    )
  }
  const Icon = tone === 'profit' ? CheckCircle2 : tone === 'loss' ? TriangleAlert : Clock3
  return (
    <div
      data-decision-tone={tone}
      className={
        'space-y-1 rounded-control border px-3 py-2 ' + DECISION_CLASSES[tone] + (className ? ` ${className}` : '')
      }
    >
      <p className="flex items-center gap-1.5 font-display text-xs font-semibold">
        <Icon className="size-3.5" aria-hidden /> {meta.label}
      </p>
      <p className="text-micro leading-relaxed text-text2">{meta.note}</p>
      {children}
    </div>
  )
}
