import { Newspaper, TrendingUp } from 'lucide-react'

import type { DailyRecap } from '../../api/types'
import { formatIndexMicros, formatUsd, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { ChangeBadge } from '../ui/Usd'

/** Daily market recap card generated automatically at each game-day boundary. */
export function NewsDailyRecapCard({ recap }: { recap: DailyRecap | null | undefined }) {
  if (!recap) {
    return null
  }
  return (
    <section
      className="relative overflow-hidden rounded-panel border border-line bg-surface p-4 shadow-card"
      aria-label="Daily market recap"
      data-testid="daily-recap-card"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="micro-label flex items-center gap-1.5 text-lavender-dim/80">
            <Newspaper className="size-3.5" aria-hidden /> Daily market recap · day{' '}
            {recap.day_index}
          </p>
          <h2 className="mt-1 font-display text-base font-semibold text-text">
            {recap.headline}
          </h2>
        </div>
        <Badge tone="info">{humanizeKey(recap.regime)}</Badge>
      </div>
      <div className="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-4">
        <div className="rounded-card border border-line bg-raised/35 px-3 py-2">
          <p className="text-[10px] tracking-wide text-text3 uppercase">V730 index</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {formatIndexMicros(recap.index_value_micros)}
          </p>
        </div>
        <div className="rounded-card border border-line bg-raised/35 px-3 py-2">
          <p className="text-[10px] tracking-wide text-text3 uppercase">24h change</p>
          <div className="mt-0.5">
            <ChangeBadge bps={recap.change_24h_bps} />
          </div>
        </div>
        <div className="rounded-card border border-line bg-raised/35 px-3 py-2">
          <p className="text-[10px] tracking-wide text-text3 uppercase">24h volume</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {formatUsd(recap.volume_gross_cents)}
          </p>
        </div>
        <div className="rounded-card border border-line bg-raised/35 px-3 py-2">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Top mover</p>
          {recap.top_mover_sku ? (
            <p className="num mt-0.5 flex items-center gap-1.5 truncate text-xs font-semibold text-text">
              <TrendingUp className="size-3.5 text-lavender-dim" aria-hidden />
              {recap.top_mover_name?.trim() ||
                itemDisplayName({ sku: recap.top_mover_sku })}
              <ChangeBadge bps={recap.top_mover_change_bps} compact />
            </p>
          ) : (
            <p className="mt-0.5 text-xs text-text3">Flat tape</p>
          )}
        </div>
      </div>
      {(recap.active_events.length > 0 || recap.active_boom_kinds.length > 0) && (
        <div className="mt-2.5 flex flex-wrap gap-1.5">
          {recap.active_events.map((event) => (
            <Badge key={event} tone="lavender">
              {event}
            </Badge>
          ))}
          {recap.active_boom_kinds.map((kind) => (
            <Badge key={kind} tone="warn">
              Boom: {humanizeKey(kind)}
            </Badge>
          ))}
        </div>
      )}
    </section>
  )
}
