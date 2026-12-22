import { Link } from 'react-router-dom'
import { CheckCircle2 } from 'lucide-react'

import type { PredictionConfig, PredictionMarketItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import {
  formatPredictionCents,
  formatPredictionPercent,
  predictionOutcomeLabel,
  predictionStatusTone,
} from '../../lib/predictions'
import { Badge } from '../../components/ui/Badge'
import { EmptyState } from '../../components/ui/States'

export function ResolvedMarketsSection({
  settledMarkets,
  config,
}: {
  settledMarkets: PredictionMarketItem[]
  config: PredictionConfig | undefined
}) {
  return (
      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-profit">
            <CheckCircle2 className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Resolved history</h2>
            <p className="text-[11px] text-text3">
              Deterministic outcomes and void fallbacks — winning shares paid 100¢; void pays{' '}
              {config ? `${formatUsd(config.void_payout_cents)} / share` : 'the configured payout'}.
            </p>
          </div>
        </header>
        {settledMarkets.length === 0 ? (
          <div className="p-4">
            <EmptyState
              icon={<CheckCircle2 className="size-5" />}
              title="Nothing resolved yet"
              description="Markets settle automatically at their resolve time from world state. Outcomes and payouts will be listed here."
            />
          </div>
        ) : (
          <ul className="divide-y divide-line/70">
            {settledMarkets.map((item) => {
              const market = item.market
              const isVoid = item.status === 'void'
              return (
                <li key={item.market_id} className="p-4">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge tone="lavender">{humanizeKey(item.category || 'event')}</Badge>
                        <Badge tone={predictionStatusTone(item.status)}>
                          {isVoid
                            ? config
                              ? `Void · ${formatPredictionCents(config.void_payout_cents)} / share`
                              : 'Void'
                            : 'Resolved'}
                        </Badge>
                        <Link
                          to={`/predictions/${encodeURIComponent(item.market_id)}`}
                          className="font-display text-sm font-semibold text-text hover:text-lavender-dim"
                        >
                          {item.question}
                        </Link>
                      </div>
                      <p className="mt-1.5 text-xs text-text2">
                        {predictionOutcomeLabel(item.status, market.resolved_outcome, config?.void_payout_cents)}
                        {market.resolution_detail ? ` — ${market.resolution_detail}` : ''}
                      </p>
                      <p className="num mt-1 text-[10px] text-text3">
                        {item.market_id} · closed {formatWorldTime(market.close_at_ms)} · resolved{' '}
                        {formatWorldTime(market.resolved_at_ms ?? item.resolve_at_ms)}
                      </p>
                    </div>
                    <div className="grid shrink-0 grid-cols-3 gap-2 text-right text-[11px]">
                      <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-1.5">
                        <p className="text-[9px] tracking-wide text-text3 uppercase">Outcome</p>
                        <p
                          className={cn(
                            'num mt-0.5 font-semibold',
                            isVoid
                              ? 'text-warn'
                              : market.resolved_outcome
                                ? 'text-profit'
                                : 'text-loss',
                          )}
                        >
                          {isVoid ? 'VOID' : market.resolved_outcome ? 'YES' : 'NO'}
                        </p>
                      </div>
                      <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-1.5">
                        <p className="text-[9px] tracking-wide text-text3 uppercase">Final YES</p>
                        <p className="num mt-0.5 font-semibold text-text">
                          {formatPredictionPercent(item.price_yes_cents)}
                        </p>
                      </div>
                      <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-1.5">
                        <p className="text-[9px] tracking-wide text-text3 uppercase">Payout</p>
                        <p className="num mt-0.5 font-semibold text-text">
                          {formatUsd(market.total_payout_cents)}
                        </p>
                      </div>
                    </div>
                  </div>
                </li>
              )
            })}
          </ul>
        )}
      </section>
  )
}
