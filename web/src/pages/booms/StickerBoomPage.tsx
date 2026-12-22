import { Link } from 'react-router-dom'
import {
  ArrowRight,
  Flame,
  History,
  Sparkles,
  Timer,
  TrendingUp,
} from 'lucide-react'

import type { BoomMoverView } from '../../api/types'
import { useBooms } from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Countdown } from '../../components/ui/Countdown'
import { ItemImage } from '../../components/ui/ItemImage'
import { ProgressBar } from '../../components/ui/ProgressBar'
import { Sparkline } from '../../components/ui/Sparkline'
import { ErrorState } from '../../components/ui/States'
import { Skeleton } from '../../components/ui/Skeleton'

function MoverRow({ mover }: { mover: BoomMoverView }) {
  const displayName = itemDisplayName({ name: mover.name, sku: mover.sku })
  return (
    <Link
      to={`/market/${encodeURIComponent(mover.sku)}`}
      className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3 rounded-card border border-line bg-bg/40 px-3 py-2 transition-colors hover:border-lavender-dim/55 sm:grid-cols-[minmax(0,1fr)_72px_80px_90px_90px]"
    >
      <div className="flex min-w-0 items-center gap-2.5">
        <ItemImage image={mover.image} alt={displayName} className="size-10 shrink-0" />
        <div className="min-w-0">
          <p className="truncate text-xs font-semibold text-white" title={displayName}>
            {displayName}
          </p>
          <p className="mt-0.5 flex items-center gap-1.5 text-[10px] text-text3">
            {humanizeKey(mover.category)}
            {mover.in_active_boom && (
              <span className="rounded-full border border-warn/40 bg-warn/10 px-1.5 py-px text-[9px] font-semibold text-warn">
                Boom target
              </span>
            )}
          </p>
        </div>
      </div>
      <div className="hidden sm:block">
        <Sparkline
          data={mover.sparkline}
          width={68}
          height={26}
          positive={(mover.change_24h_bps ?? 0) >= 0}
          className="h-7 w-full"
          ariaLabel={`${displayName} price sparkline`}
        />
      </div>
      <p className="num text-right text-xs font-semibold text-white sm:text-left">
        {formatUsd(mover.price_cents)}
      </p>
      <p
        className={cn(
          'num hidden text-right text-xs font-semibold sm:block',
          (mover.change_24h_bps ?? 0) >= 0 ? 'text-mint' : 'text-loss',
        )}
      >
        {mover.change_24h_bps != null
          ? formatPercentBps(mover.change_24h_bps, { decimals: 1 })
          : '—'}
      </p>
      <p className="num hidden text-right text-[10px] text-text3 sm:block">
        {mover.change_7d_bps != null
          ? formatPercentBps(mover.change_7d_bps, { decimals: 1 })
          : '—'}
        <span className="block">vol {formatQty(mover.volume_24h_qty)}</span>
      </p>
    </Link>
  )
}

export function StickerBoomPage() {
  const worldNow = useWorldNow()
  const boomsQuery = useBooms(16)
  const data = boomsQuery.data
  const active = data?.active ?? []
  const upcoming = data?.upcoming ?? []
  const history = data?.history ?? []
  const gainers = data?.gainers ?? []

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(251,146,60,0.14), transparent 58%), radial-gradient(55% 110% at 96% 0%, rgba(128,108,245,0.14), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex min-w-0 items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-warn/35 bg-warn/10 text-warn shadow-[0_0_28px_-10px_rgba(251,146,60,0.8)]">
              <Flame className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-warn/85">Boom hub · Live waves · History</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Sticker Boom
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">
                Active sticker, category and collection booms, upcoming wave countdowns, real
                market gainers among sticker and boom-target SKUs, and the archive of past booms —
                all driven automatically by the deterministic world scheduler.
              </p>
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            <Link
              to="/trade?category=stickers&only_below_steam=1"
              className="inline-flex h-9 items-center gap-1.5 rounded-control border border-mint/40 bg-mint/10 px-3 text-xs font-semibold text-mint transition-colors hover:bg-mint/20"
            >
              Trade stickers below Steam <ArrowRight className="size-3.5" aria-hidden />
            </Link>
            <Link
              to="/trade?only_below_steam=1"
              className="inline-flex h-9 items-center gap-1.5 rounded-control border border-purple/45 bg-purple/15 px-3 text-xs font-semibold text-lavender transition-colors hover:bg-purple/25"
            >
              Trade below Steam <ArrowRight className="size-3.5" aria-hidden />
            </Link>
          </div>
        </div>
      </section>

      {boomsQuery.isError && !data ? (
        <ErrorState
          error={boomsQuery.error}
          title="Could not load boom data"
          onRetry={() => void boomsQuery.refetch()}
        />
      ) : boomsQuery.isLoading && !data ? (
        <div className="grid gap-3 md:grid-cols-2">
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-44 rounded-panel" />
          ))}
        </div>
      ) : (
        <>
          <section aria-label="Active and upcoming booms" className="space-y-3">
            <h2 className="flex items-center gap-1.5 font-display text-base font-semibold text-white">
              <Flame className="size-4 text-warn" aria-hidden /> Active & upcoming booms
            </h2>
            {active.length === 0 && upcoming.length === 0 ? (
              <div className="rounded-panel border border-dashed border-line px-4 py-6 text-center text-xs text-text3">
                No boom wave is active right now. The scheduler will open the next wave
                automatically — check back or set your Trade filters to Below Steam.
              </div>
            ) : (
              <div className="grid gap-3 md:grid-cols-2">
                {active.map((boom) => (
                  <article
                    key={boom.id}
                    data-testid="boom-card"
                    className={cn(
                      'rounded-panel border p-4',
                      boom.is_bust
                        ? 'border-warn/35 bg-warn/[0.045]'
                        : 'border-purple/30 bg-purple/[0.05]',
                    )}
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="flex flex-wrap items-center gap-1.5 font-display text-sm font-semibold text-text">
                          {boom.title}
                          <span
                            className={cn(
                              'rounded-full border px-1.5 py-px text-[9px] font-semibold uppercase',
                              boom.is_bust
                                ? 'border-warn/40 text-warn'
                                : 'border-mint/35 text-mint',
                            )}
                          >
                            {boom.is_bust ? 'Bust' : humanizeKey(boom.phase)}
                          </span>
                        </p>
                        <p className="mt-1 text-[11px] leading-relaxed text-text2">
                          {boom.description}
                        </p>
                      </div>
                      <div className="rounded-card border border-line bg-bg/50 px-2.5 py-1.5 text-right">
                        <p className="flex items-center justify-end gap-1 text-[9px] tracking-wide text-text3 uppercase">
                          <Timer className="size-2.5" aria-hidden /> Ends in
                        </p>
                        <Countdown
                          targetMs={boom.ends_at_ms}
                          nowMs={worldNow}
                          className="text-xs font-semibold text-text"
                        />
                      </div>
                    </div>
                    <div className="mt-2.5 flex flex-wrap gap-1">
                      {[...boom.categories, ...boom.collections, ...boom.targets]
                        .slice(0, 6)
                        .map((target) => (
                          <span
                            key={target}
                            className="rounded-full border border-line px-1.5 py-0.5 text-[9px] text-text2"
                          >
                            {humanizeKey(target)}
                          </span>
                        ))}
                    </div>
                    <div className="mt-3">
                      <div className="mb-1 flex items-center justify-between text-[10px] text-text3">
                        <span>Boom progress</span>
                        <span className="num">{formatPercentBps(boom.progress_bps, { signed: false, decimals: 0 })}</span>
                      </div>
                      <ProgressBar value={boom.progress_bps} max={10_000} tone="lavender-dim" size="xs" />
                    </div>
                    <p className="num mt-2 flex flex-wrap gap-x-3 gap-y-1 text-[10px] text-text3">
                      <span>
                        Reference{' '}
                        {formatPercentBps(boom.reference_rise_bps, {
                          signed: true,
                          decimals: 1,
                          trim: true,
                        })}
                      </span>
                      <span>
                        Demand{' '}
                        {formatPercentBps(boom.demand_rise_bps, {
                          signed: true,
                          decimals: 1,
                          trim: true,
                        })}
                      </span>
                      <span>
                        Supply wave {boom.supply_injected_qty}/{boom.supply_wave_qty}
                      </span>
                    </p>
                  </article>
                ))}
                {upcoming.map((wave) => (
                  <article
                    key={`${wave.scheduled_at_ms}`}
                    data-testid="boom-upcoming-card"
                    className="rounded-panel border border-dashed border-lavender-dim/40 bg-bg/35 p-4"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
                          <Sparkles className="size-3.5 text-lavender" aria-hidden />
                          {wave.title}
                        </p>
                        <p className="mt-1 text-[11px] leading-relaxed text-text2">
                          {wave.description}
                        </p>
                        <p className="num mt-2 text-[10px] text-text3">
                          Scheduled {formatWorldTime(wave.scheduled_at_ms)}
                        </p>
                      </div>
                      <div className="rounded-card border border-line bg-bg/50 px-2.5 py-1.5 text-right">
                        <p className="text-[9px] tracking-wide text-text3 uppercase">Starts in</p>
                        <Countdown
                          targetMs={wave.scheduled_at_ms}
                          nowMs={worldNow}
                          className="text-xs font-semibold text-lavender"
                        />
                      </div>
                    </div>
                  </article>
                ))}
              </div>
            )}
          </section>

          <section aria-label="Top gainers" className="space-y-2.5">
            <h2 className="flex items-center gap-1.5 font-display text-base font-semibold text-white">
              <TrendingUp className="size-4 text-mint" aria-hidden /> Top gainers — stickers & boom
              targets
            </h2>
            <div className="hidden grid-cols-[minmax(0,1fr)_72px_80px_90px_90px] gap-3 px-3 text-[9px] font-semibold tracking-wide text-text3 uppercase sm:grid">
              <span>Item</span>
              <span>24h</span>
              <span>Price</span>
              <span>24h change</span>
              <span className="text-right">7d / volume</span>
            </div>
            {gainers.length === 0 ? (
              <p className="rounded-panel border border-dashed border-line px-4 py-5 text-center text-xs text-text3">
                No positive 24h movers are recorded for stickers or boom targets yet.
              </p>
            ) : (
              <div className="space-y-1.5" data-testid="boom-gainers">
                {gainers.map((mover) => (
                  <MoverRow key={mover.sku} mover={mover} />
                ))}
              </div>
            )}
          </section>

          <section aria-label="Past booms" className="space-y-2.5">
            <h2 className="flex items-center gap-1.5 font-display text-base font-semibold text-white">
              <History className="size-4 text-lavender-dim" aria-hidden /> Past booms
            </h2>
            {history.length === 0 ? (
              <p className="rounded-panel border border-dashed border-line px-4 py-5 text-center text-xs text-text3">
                No completed boom waves are archived yet. Finished waves will appear here with their
                realized reference and demand moves.
              </p>
            ) : (
              <div className="grid gap-2.5 md:grid-cols-2" data-testid="boom-history">
                {history.map((record) => (
                  <article
                    key={`${record.id}:${record.ended_at_ms}`}
                    className="rounded-panel border border-line bg-surface p-3"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <p className="flex flex-wrap items-center gap-1.5 font-display text-sm font-semibold text-text">
                        {record.title}
                        {record.is_bust && (
                          <span className="rounded-full border border-warn/40 bg-warn/10 px-1.5 py-px text-[9px] font-semibold text-warn">
                            Bust
                          </span>
                        )}
                      </p>
                      <span className="num text-[10px] text-text3">
                        {formatWorldTime(record.started_at_ms)} → {formatWorldTime(record.ended_at_ms)}
                      </span>
                    </div>
                    <p className="num mt-2 flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-text2">
                      <span>
                        Reference{' '}
                        {formatPercentBps(record.reference_applied_bps, {
                          signed: true,
                          decimals: 1,
                          trim: true,
                        })}
                      </span>
                      <span>
                        Demand{' '}
                        {formatPercentBps(record.demand_applied_bps, {
                          signed: true,
                          decimals: 1,
                          trim: true,
                        })}
                      </span>
                      <span>Supply {formatQty(record.supply_injected_qty)}</span>
                    </p>
                    {record.targets.length > 0 && (
                      <p className="mt-2 truncate text-[10px] text-text3">
                        Targets: {record.targets.slice(0, 5).join(', ')}
                        {record.targets.length > 5 ? ` +${record.targets.length - 5}` : ''}
                      </p>
                    )}
                  </article>
                ))}
              </div>
            )}
          </section>
        </>
      )}
    </div>
  )
}
