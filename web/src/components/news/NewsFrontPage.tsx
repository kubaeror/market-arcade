import { useMemo, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import {
  ArrowRight,
  BarChart3,
  CalendarClock,
  Eye,
  Flame,
  Newspaper,
  Radio,
  TrendingDown,
  TrendingUp,
} from 'lucide-react'

import { useCalendar, useMarketItems, useWorldStatus } from '../../hooks/queries'
import {
  useConsensusAll,
  useNewsList,
  useRegime,
  useSentiment,
} from '../../hooks/newsQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import {
  credibilityLabel,
  credibilityTone,
  newsCategoryLabel,
  newsCategoryTone,
  topMovers,
} from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { Countdown } from '../ui/Countdown'
import { ItemImage } from '../ui/ItemImage'
import { ProgressBar } from '../ui/ProgressBar'
import { Skeleton, SkeletonRows } from '../ui/Skeleton'
import { EmptyState } from '../ui/States'
import { ChangeBadge } from '../ui/Usd'
import { MarketPulseHero } from './MarketPulseHero'

export function NewsFrontPage({
  onOpenArticle,
}: {
  onOpenArticle: (id: string) => void
}) {
  const worldNow = useWorldNow()
  const statusQuery = useWorldStatus()
  const regimeQuery = useRegime()
  const newsQuery = useNewsList({ page: 1, per_page: 18 })
  const moversQuery = useMarketItems({ sort: 'top_volume', page: 1, per_page: 100 })
  const sentimentQuery = useSentiment()
  const consensusQuery = useConsensusAll(true)
  const calendarQuery = useCalendar()

  const articles = useMemo(() => newsQuery.data?.items ?? [], [newsQuery.data?.items])
  const movers = useMemo(
    () => topMovers(moversQuery.data?.items ?? [], 5),
    [moversQuery.data?.items],
  )
  const consensusMovers = useMemo(() => {
    const items = [...(consensusQuery.data?.items ?? [])]
    items.sort(
      (a, b) => Math.abs(b.expected_change_bps) - Math.abs(a.expected_change_bps),
    )
    return items.slice(0, 5)
  }, [consensusQuery.data?.items])
  const thumbSkus = useMemo(() => {
    const set = new Set<string>()
    for (const article of articles) {
      const sku = article.featured_items[0] ?? article.related_skus[0]
      if (sku) set.add(sku)
    }
    return [...set]
  }, [articles])
  const thumbLookup = useSkuLookup(thumbSkus)
  const sentiment = sentimentQuery.data
  const calendar = calendarQuery.data
  const activeEvents = calendar?.active_events ?? []
  const upcoming = useMemo(
    () =>
      [...(calendar?.known_events ?? [])]
        .filter((event) => !event.active && event.starts_at_ms > worldNow)
        .sort((a, b) => a.starts_at_ms - b.starts_at_ms)
        .slice(0, 5),
    [calendar?.known_events, worldNow],
  )
  const rumors = useMemo(
    () => (calendar?.rumors ?? []).filter((rumor) => rumor.status === 'open').slice(0, 4),
    [calendar?.rumors],
  )
  const whaleAlerts = (regimeQuery.data?.whale_alerts ?? []).slice(0, 4)
  const status = statusQuery.data

  return (
    <div className="space-y-4">
      <MarketPulseHero status={status} regime={regimeQuery.data} />

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_370px] xl:items-start">
        <div className="min-w-0 space-y-4">
          <Panel
            title="Top movers · 24h"
            subtitle="Largest percentage moves across the catalog"
            icon={<TrendingUp className="size-4" aria-hidden />}
            tone="cyan"
            action={
              <Link
                to="/market"
                className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
              >
                Open Market <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {moversQuery.isLoading && !moversQuery.data ? (
              <SkeletonRows rows={4} />
            ) : movers.gainers.length === 0 && movers.losers.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No 24h movers recorded yet — prices update as ticks and trades print marks.
              </p>
            ) : (
              <div className="grid gap-4 md:grid-cols-2">
                <MoverColumn title="Gainers" tone="profit" items={movers.gainers} icon={<TrendingUp className="size-3.5" aria-hidden />} />
                <MoverColumn title="Losers" tone="loss" items={movers.losers} icon={<TrendingDown className="size-3.5" aria-hidden />} />
              </div>
            )}
          </Panel>

          <Panel
            title="Latest headlines"
            subtitle="Generated deterministically from world data, tape prints, events and rumors"
            icon={<Newspaper className="size-4" aria-hidden />}
            tone="gold"
            action={
              newsQuery.data ? (
                <span className="num text-[11px] text-text3">{newsQuery.data.total} stories</span>
              ) : undefined
            }
          >
            {newsQuery.isLoading && !newsQuery.data ? (
              <div className="grid gap-3 sm:grid-cols-2">
                {Array.from({ length: 4 }).map((_, index) => (
                  <Skeleton key={index} className="h-40 rounded-card" />
                ))}
              </div>
            ) : articles.length === 0 ? (
              <EmptyState
                icon={<Newspaper className="size-5" />}
                title="The newsroom is warming up"
                description="Stories are written from real world data as ticks, big prints, macro events, rumors and Armory rotations happen. Check the world calendar for what is coming next."
                action={
                  <Link to="/news?tab=calendar" className="text-xs font-semibold text-cyan hover:underline">
                    Open calendar
                  </Link>
                }
              />
            ) : (
              <div className="grid gap-3 sm:grid-cols-2">
                {articles.map((article) => {
                  const thumbSku = article.featured_items[0] ?? article.related_skus[0]
                  const thumb = thumbSku ? thumbLookup.get(thumbSku) : undefined
                  return (
                    <button
                      key={article.id}
                      type="button"
                      onClick={() => onOpenArticle(article.id)}
                      className="group flex flex-col overflow-hidden rounded-card border border-line bg-bg/35 text-left transition-all hover:-translate-y-0.5 hover:border-line-strong hover:shadow-pop"
                    >
                      <div className="relative flex h-24 items-center justify-between overflow-hidden border-b border-line bg-gradient-to-br from-raised/80 via-bg to-surface px-3.5">
                        <div
                          aria-hidden
                          className="pointer-events-none absolute inset-0 opacity-40"
                          style={{
                            background:
                              article.category === 'vault'
                                ? 'radial-gradient(70% 120% at 10% 0%, rgba(245,196,81,0.35), transparent 65%)'
                                : article.category === 'whale_watch'
                                  ? 'radial-gradient(70% 120% at 10% 0%, rgba(91,168,255,0.35), transparent 65%)'
                                  : 'radial-gradient(70% 120% at 10% 0%, rgba(57,208,195,0.3), transparent 65%)',
                          }}
                        />
                        <div className="relative z-10 flex flex-wrap items-center gap-1.5">
                          <Badge tone={newsCategoryTone(article.category)}>
                            {newsCategoryLabel(article.category)}
                          </Badge>
                          {article.is_rumor && (
                            <Badge tone={credibilityTone(article.credibility)}>
                              Rumour · {credibilityLabel(article.credibility)}
                            </Badge>
                          )}
                        </div>
                        {thumb && (
                          <ItemImage
                            image={thumb.image}
                            alt={thumb.name}
                            className="relative z-10 size-16 shrink-0 rounded-lg"
                          />
                        )}
                      </div>
                      <div className="flex flex-1 flex-col p-3.5">
                        <h3 className="font-display text-sm leading-snug font-semibold text-text group-hover:text-cyan">
                          {article.headline}
                        </h3>
                        <p className="mt-1 line-clamp-2 text-[11px] leading-relaxed text-text2">
                          {article.lead}
                        </p>
                        <div className="mt-auto flex items-center justify-between gap-2 pt-2.5 text-[10px] text-text3">
                          <span className="truncate">{article.author || 'VAULT730 Desk'}</span>
                          <span className="num shrink-0">{formatWorldTime(article.world_time_ms)}</span>
                        </div>
                      </div>
                    </button>
                  )
                })}
              </div>
            )}
          </Panel>

          {whaleAlerts.length > 0 && (
            <Panel
              title="Whale Watch"
              subtitle="Public footprint alerts derived from fills and tracked float"
              icon={<Eye className="size-4" aria-hidden />}
            >
              <ul className="space-y-2">
                {whaleAlerts.map((alert) => (
                  <li
                    key={alert.id}
                    className="rounded-card border border-info/20 bg-info/[0.04] px-3 py-2.5 text-xs"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <Link
                        to={`/market/${encodeURIComponent(alert.sku)}`}
                        className="font-display font-semibold text-text hover:text-cyan"
                      >
                        {alert.sku}
                      </Link>
                      <span className="num text-[10px] text-text3">
                        {formatUsd(alert.notional_cents)} · {formatWorldTime(alert.at_ms)}
                      </span>
                    </div>
                    <p className="mt-1 text-[11px] text-text2">{alert.note}</p>
                    <p className="num mt-1 text-[10px] text-text3">
                      {alert.actor_id} · net buy {alert.net_buy_units} units ·{' '}
                      {(alert.float_share_bps / 100).toFixed(1)}% of estimated float
                    </p>
                  </li>
                ))}
              </ul>
            </Panel>
          )}
        </div>

        <div className="min-w-0 space-y-4">
          <Panel
            title="Analyst Desk"
            subtitle="Consensus targets & daily sentiment poll"
            icon={<BarChart3 className="size-4" aria-hidden />}
            tone="cyan"
            action={
              <Link
                to="/portfolio?tab=analyst"
                className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
              >
                Full desk <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {sentimentQuery.isLoading && !sentiment ? (
              <SkeletonRows rows={5} />
            ) : (
              <div className="space-y-3">
                {sentiment && (
                  <div className="rounded-card border border-line bg-bg/40 p-3">
                    <div className="flex items-center justify-between gap-2 text-[11px]">
                      <span className="font-display font-semibold text-text2">Sentiment Poll</span>
                      <span className="num text-text3">
                        {sentiment.sample_size} firms · day {sentiment.day}
                      </span>
                    </div>
                    <div className="mt-2 space-y-1.5">
                      <SentimentBar label="Bullish" bps={sentiment.bullish_bps} tone="profit" />
                      <SentimentBar label="Bearish" bps={sentiment.bearish_bps} tone="loss" />
                      <SentimentBar label="Neutral" bps={sentiment.neutral_bps} tone="cyan" />
                    </div>
                  </div>
                )}
                {consensusMovers.length > 0 ? (
                  <div className="overflow-x-auto">
                    <table className="w-full text-left text-[11px]">
                      <thead className="border-b border-line text-[9px] tracking-wide text-text3 uppercase">
                        <tr>
                          <th className="py-1.5 pr-2">SKU</th>
                          <th className="px-2 py-1.5 text-right">Target</th>
                          <th className="px-2 py-1.5 text-right">Expected</th>
                          <th className="py-1.5 pl-2 text-right">Bullish</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-line/60">
                        {consensusMovers.map((row) => (
                          <tr key={row.sku}>
                            <td className="max-w-[130px] truncate py-1.5 pr-2">
                              <Link
                                to={`/market/${encodeURIComponent(row.sku)}`}
                                className="text-text hover:text-cyan"
                              >
                                {row.sku}
                              </Link>
                            </td>
                            <td className="num px-2 py-1.5 text-right text-text2">
                              {formatUsd(row.median_target_cents)}
                            </td>
                            <td className="px-2 py-1.5 text-right">
                              <ChangeBadge bps={row.expected_change_bps} compact />
                            </td>
                            <td className="num py-1.5 pl-2 text-right text-text2">
                              {(row.bullish_bps / 100).toFixed(0)}%
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                ) : (
                  <p className="text-[11px] text-text3">
                    Analyst consensus appears once the first day boundary runs.
                  </p>
                )}
              </div>
            )}
          </Panel>

          <Panel
            title="Upcoming calendar"
            subtitle="Known scheduled events and active policies"
            icon={<CalendarClock className="size-4" aria-hidden />}
            tone="gold"
            action={
              <Link
                to="/news?tab=calendar"
                className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
              >
                Calendar <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {calendarQuery.isLoading && !calendar ? (
              <SkeletonRows rows={4} />
            ) : activeEvents.length === 0 && upcoming.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                No scheduled events in view. The world director can trigger flash events and macro
                policies at any 12h slot.
              </p>
            ) : (
              <ul className="space-y-1.5 text-xs">
                {activeEvents.slice(0, 3).map((event) => (
                  <li
                    key={event.id}
                    className="flex items-center justify-between gap-2 rounded-lg border border-gold/20 bg-gold/[0.04] px-2.5 py-1.5"
                  >
                    <span className="min-w-0">
                      <span className="flex items-center gap-1.5 truncate font-medium text-text">
                        <Flame className="size-3 text-gold" aria-hidden /> {event.name}
                      </span>
                      <span className="text-[10px] text-text3">{humanizeKey(event.tier)} · active</span>
                    </span>
                    <Countdown targetMs={event.end_at_ms} nowMs={worldNow} prefix="ends" className="shrink-0 font-semibold text-gold" />
                  </li>
                ))}
                {upcoming.map((event) => (
                  <li
                    key={event.template_id}
                    className="flex items-center justify-between gap-2 rounded-lg border border-line bg-bg/40 px-2.5 py-1.5"
                  >
                    <span className="min-w-0">
                      <span className="block truncate font-medium text-text">{event.name}</span>
                      <span className="num text-[10px] text-text3">
                        {formatWorldTime(event.starts_at_ms)}
                      </span>
                    </span>
                    <Countdown targetMs={event.starts_at_ms} nowMs={worldNow} prefix="in" className="shrink-0 font-semibold text-cyan" />
                  </li>
                ))}
              </ul>
            )}
          </Panel>

          <Panel
            title="Rumour mill"
            subtitle="Unresolved rumours with credibility tiers"
            icon={<Radio className="size-4" aria-hidden />}
          >
            {rumors.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                No open rumours right now. The newsroom files new speculation each game day.
              </p>
            ) : (
              <ul className="space-y-2">
                {rumors.map((rumor) => (
                  <li key={rumor.id} className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
                    <div className="flex flex-wrap items-center justify-between gap-1.5">
                      <Badge tone={credibilityTone(rumor.credibility_tier)}>
                        {credibilityLabel(rumor.credibility_tier)} ·{' '}
                        {(rumor.credibility_bps / 100).toFixed(0)}%
                      </Badge>
                      <span className="num text-[10px] text-text3">
                        {formatWorldTime(rumor.created_at_ms)}
                      </span>
                    </div>
                    <p className="mt-1 text-[11px] leading-relaxed text-text2">{rumor.headline}</p>
                    <ProgressBar
                      value={rumor.credibility_bps}
                      max={10_000}
                      tone={
                        rumor.credibility_tier === 'high'
                          ? 'profit'
                          : rumor.credibility_tier === 'medium'
                            ? 'warn'
                            : 'loss'
                      }
                      size="xs"
                      className="mt-1.5"
                    />
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      </div>
    </div>
  )
}

function MoverColumn({
  title,
  tone,
  items,
  icon,
}: {
  title: string
  tone: 'profit' | 'loss'
  items: ReturnType<typeof topMovers>['gainers']
  icon: ReactNode
}) {
  return (
    <div>
      <p
        className={cn(
          'mb-2 flex items-center gap-1.5 font-display text-[11px] font-semibold tracking-wide uppercase',
          tone === 'profit' ? 'text-profit' : 'text-loss',
        )}
      >
        {icon} {title}
      </p>
      {items.length === 0 ? (
        <p className="text-[11px] text-text3">No moves in this direction yet.</p>
      ) : (
        <ul className="space-y-1.5">
          {items.map((item) => (
            <li key={item.sku}>
              <Link
                to={`/market/${encodeURIComponent(item.sku)}`}
                className="flex items-center gap-2.5 rounded-lg border border-line bg-bg/35 px-2 py-1.5 transition-colors hover:border-line-strong"
              >
                <ItemImage
                  image={item.image}
                  alt={item.name}
                  className="size-9 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-xs font-medium text-text">{item.name}</p>
                  <p className="num text-[10px] text-text3">{formatUsd(item.reference_price_cents)} ref</p>
                </div>
                <ChangeBadge bps={item.change_24h_bps} />
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

function SentimentBar({
  label,
  bps,
  tone,
}: {
  label: string
  bps: number
  tone: 'profit' | 'loss' | 'cyan'
}) {
  return (
    <div className="flex items-center gap-2 text-[10px]">
      <span className="w-12 shrink-0 text-text3">{label}</span>
      <ProgressBar value={bps} max={10_000} tone={tone} size="xs" className="flex-1" />
      <span className="num w-11 shrink-0 text-right text-text2">{formatPercentBps(bps, { signed: false, decimals: 1 })}</span>
    </div>
  )
}
