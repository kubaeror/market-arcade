import type { ReactNode } from 'react'
import { Info, Landmark, Percent, Scale, ShieldCheck } from 'lucide-react'

import type { PredictionConfig } from '../../api/types'
import { formatRateBps, formatUsd } from '../../lib/format'

/** Static product-rule explainer (no odds computation; values from server config). */
export function RulesExplainer({ config }: { config?: PredictionConfig | null }) {
  const fee = config ? formatRateBps(config.fee_bps) : '1.00%'
  const voidPayout = config ? formatUsd(config.void_payout_cents) : null
  const maxPosition = config ? formatUsd(config.max_profile_position_cents) : null
  return (
    <section
      aria-label="Prediction market rules"
      className="rounded-card border border-lavender-dim/20 bg-lavender-dim/[0.035] p-3.5"
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="flex size-7 items-center justify-center rounded-lg border border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim">
          <Info className="size-3.5" aria-hidden />
        </span>
        <h2 className="font-display text-xs font-semibold tracking-wide text-text uppercase">
          How Vault Predictions work
        </h2>
        <span className="text-[10px] text-text3">
          Settled in Vault Balance · separate from the skin Global Tape
        </span>
      </div>
      <div className="mt-3 grid gap-2.5 text-[11px] leading-relaxed text-text2 sm:grid-cols-2 xl:grid-cols-4">
        <RuleItem
          icon={<Scale className="size-3.5" aria-hidden />}
          title="No shorting, no leverage"
          body="You can only buy YES or NO shares you pay for in full. Maximum loss is the amount paid plus fee — shares can never go below 0¢."
        />
        <RuleItem
          icon={<Percent className="size-3.5" aria-hidden />}
          title={`${fee} trading fee`}
          body="A fee applies on each trade to House Treasury. Prices are set by the CPMM pool (1–99¢) and equal the implied probability."
        />
        <RuleItem
          icon={<ShieldCheck className="size-3.5" aria-hidden />}
          title={voidPayout ? `Void pays ${voidPayout} / share` : 'Void payout'}
          body={`If a market cannot be determined at resolution it resolves void and pays ${voidPayout ?? 'the server-configured payout'} per share. Winning shares pay 100¢; losing shares pay 0¢.`}
        />
        <RuleItem
          icon={<Landmark className="size-3.5" aria-hidden />}
          title="Vault Balance settlement"
          body={`Buys debit and sells credit Vault Balance. Winning payouts settle there automatically${maxPosition ? `; per-market exposure is capped at ${maxPosition}` : ''}.`}
        />
      </div>
    </section>
  )
}

function RuleItem({
  icon,
  title,
  body,
}: {
  icon: ReactNode
  title: string
  body: string
}) {
  return (
    <div className="rounded-lg border border-line/70 bg-bg/40 p-2.5">
      <p className="flex items-center gap-1.5 font-display text-[11px] font-semibold text-text">
        <span className="text-lavender-dim">{icon}</span>
        {title}
      </p>
      <p className="mt-1 text-text3">{body}</p>
    </div>
  )
}
