import { Filter, RefreshCw } from 'lucide-react'

import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'

export function ScreenerHero({
  marketCount,
  consensusCount,
  fetchedAt,
  isFetching,
  onRefresh,
}: {
  marketCount: number
  consensusCount: number
  fetchedAt: number
  isFetching: boolean
  onRefresh: () => void
}) {
  return (
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(183,167,255,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(128,108,245,0.11), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <Filter className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender-dim/80">Market / VAULT730 Screener</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Screen the whole catalog on your own terms.
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">
                Configurable columns, AND/OR conditions over discounts, spreads, demand, Vault intake,
                momentum and analyst consensus. Save named screens per profile with in-app new-match
                alerts evaluated on poll, then send selected rows to the basket or a ladder ticket.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="lavender-dim" mono>
                  {marketCount} SKUs
                </Badge>
                <Badge tone="lavender" mono>
                  {consensusCount} consensus rows
                </Badge>
                <Badge tone="neutral">Read-only query layer · server-computed values</Badge>
                {fetchedAt > 0 && (
                  <span className="num text-[10px] text-text3">
                    snapshot world ms {fetchedAt}
                  </span>
                )}
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void onRefresh()}
              loading={isFetching}
              leftIcon={<RefreshCw className="size-3.5" />}
            >
              Refresh data
            </Button>
          </div>
        </div>
      </section>
  )
}
