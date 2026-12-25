import { useMemo, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import {
  Activity,
  CalendarClock,
  Clock3,
  Flame,
  Gauge,
  Radio,
  Sparkles,
  Trophy,
} from 'lucide-react'

import { useCalendar, useWorldStatus } from '../../hooks/queries'
import { useLeague } from '../../hooks/portfolioQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { credibilityLabel, credibilityTone } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { CalendarBoomsPanel } from './CalendarBoomsPanel'
import { Countdown } from '../ui/Countdown'
import { ProgressBar } from '../ui/ProgressBar'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatPercentBps, formatWorldTime, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'

const SCHEDULE_KEYS = [
  { key: 'next_day_ms', label: 'Next day boundary' },
  { key: 'next_week_ms', label: 'Next weekly reset' },
  { key: 'next_armory_rotation_ms', label: 'Next Armory rotation' },
  { key: 'next_operation_ms', label: 'Next operation' },
  { key: 'next_major_ms', label: 'Next Major' },
] as const

export function CalendarTab() {
  const worldNow = useWorldNow()
  const calendarQuery = useCalendar()
  const statusQuery = useWorldStatus()
  const leagueQuery = useLeague(true)
  const calendar = calendarQuery.data
  const league = leagueQuery.data

  const upcoming = useMemo(
    () =>
      [...(calendar?.known_events ?? [])]
        .filter((event) => !event.active)
        .sort((a, b) => a.starts_at_ms - b.starts_at_ms),
    [calendar?.known_events],
  )
  const activeEvents = calendar?.active_events ?? []
  const rumors = useMemo(() => calendar?.rumors ?? [], [calendar])
  const rumorSkus = useMemo(
    () => rumors.map((rumor) => rumor.target_sku).filter((sku): sku is string => Boolean(sku)),
    [rumors],
  )
  const rumorLookup = useSkuLookup(rumorSkus)
  const macroState = calendar?.macro_state
  const modifiers = calendar?.macro_modifiers ?? {}
  const liveStatus = statusQuery.data
  const activeBooms = liveStatus?.active_booms ?? []
  const boomKinds =
    liveStatus?.active_boom_kinds ?? liveStatus?.campaign_summary?.active_boom_kinds ?? []
  const campaignHeadline = liveStatus?.campaign_summary?.headline ?? null

  if (calendarQuery.isLoading && !calendar) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} label="Loading calendar…" />
      </div>
    )
  }
  if (calendarQuery.isError && !calendar) {
    return (
      <ErrorState
        error={calendarQuery.error}
        title="World calendar unavailable"
        onRetry={() => void calendarQuery.refetch()}
      />
    )
  }
  if (!calendar) {
    return null
  }

  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
        {SCHEDULE_KEYS.map((entry) => {
          const target = calendar[entry.key]
          return (
            <div key={entry.key} className="card-surface p-3.5">
              <p className="flex items-center gap-1.5 text-[10px] tracking-wide text-text3 uppercase">
                <Clock3 className="size-3.5 text-lavender-dim" aria-hidden /> {entry.label}
              </p>
              <p className="num mt-1.5 text-sm font-semibold text-text">
                {target > 0 ? (
                  <Countdown
                    targetMs={target}
                    nowMs={worldNow}
                    className="text-sm font-semibold text-text"
                  />
                ) : (
                  '—'
                )}
              </p>
              <p className="num mt-0.5 text-[10px] text-text3">
                {target > 0 ? formatWorldTime(target) : 'Schedule pending'}
              </p>
            </div>
          )
        })}
      </div>

      <CalendarBoomsPanel
        booms={activeBooms}
        boomKinds={boomKinds}
        campaignHeadline={campaignHeadline}
        status={liveStatus}
        worldNow={worldNow}
      />

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)] xl:items-start">
        <div className="space-y-4">
          <Panel
            title="Active world events & macro policies"
            subtitle={`${activeEvents.length} active event${activeEvents.length === 1 ? '' : 's'} · week ${calendar.current_week_number} · day ${calendar.day_of_week}`}
            icon={<Flame className="size-4" aria-hidden />}
            tone="lavender"
          >
            {activeEvents.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No flash events or macro policies are active. The director can trigger one at the
                next 12h slot.
              </p>
            ) : (
              <ul className="space-y-2.5">
                {activeEvents.map((event) => (
                  <li
                    key={event.id}
                    className="rounded-card border border-lavender/25 bg-lavender/[0.04] p-3 text-xs"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="flex flex-wrap items-center gap-1.5 font-display text-sm font-semibold text-text">
                          {event.name}
                          <Badge tone="lavender">{humanizeKey(event.tier)}</Badge>
                          {event.source && (
                            <Badge tone="outline">{humanizeKey(event.source)}</Badge>
                          )}
                        </p>
                        <p className="mt-1 leading-relaxed text-text2">
                          {event.summary || event.description}
                        </p>
                      </div>
                      <div className="rounded-card border border-lavender/25 bg-bg/50 px-2.5 py-1.5 text-right">
                        <p className="text-micro tracking-wide text-text3 uppercase">Ends in</p>
                        <Countdown
                          targetMs={event.end_at_ms}
                          nowMs={worldNow}
                          className="font-semibold text-lavender"
                        />
                      </div>
                    </div>
                    <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                      <span className="num">
                        {formatWorldTime(event.start_at_ms)} → {formatWorldTime(event.end_at_ms)}
                      </span>
                      {event.categories.slice(0, 3).map((category) => (
                        <Badge key={category} tone="outline">
                          {humanizeKey(category)}
                        </Badge>
                      ))}
                      {event.targets.slice(0, 2).map((target) => (
                        <Badge key={target} tone="outline" mono>
                          {target}
                        </Badge>
                      ))}
                    </div>
                    {event.news_id && (
                      <p className="mt-1.5 text-[10px] text-lavender-dim">
                        Linked news article: <span className="num">{event.news_id}</span>
                      </p>
                    )}
                  </li>
                ))}
              </ul>
            )}

            {macroState && macroState.active_macro_ids.length > 0 && (
              <div className="mt-4 rounded-card border border-line bg-bg/40 p-3">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Sparkles className="size-3.5 text-lavender" aria-hidden /> Active macro modifiers
                </p>
                <div className="grid gap-2 text-[11px] sm:grid-cols-2">
                  {Object.entries(modifiers).map(([key, value]) => (
                    <div
                      key={key}
                      className="flex items-center justify-between gap-2 rounded-lg border border-line/70 bg-surface/60 px-2.5 py-1.5"
                    >
                      <span className="text-text3">{humanizeKey(key)}</span>
                      <span className="num font-medium text-text">
                        {key.includes('multiplier') || key.includes('quota')
                          ? `${(value / 10_000).toFixed(2)}x`
                          : formatPercentBps(value, { signed: false, decimals: 2 })}
                      </span>
                    </div>
                  ))}
                  <div className="flex items-center justify-between gap-2 rounded-lg border border-line/70 bg-surface/60 px-2.5 py-1.5">
                    <span className="text-text3">Liquidity condition</span>
                    <span className="font-medium text-text capitalize">
                      {humanizeKey(macroState.liquidity_condition)}
                    </span>
                  </div>
                  <div className="flex items-center justify-between gap-2 rounded-lg border border-line/70 bg-surface/60 px-2.5 py-1.5">
                    <span className="text-text3">Season</span>
                    <span className="font-medium text-text capitalize">
                      {humanizeKey(macroState.season)}
                    </span>
                  </div>
                </div>
              </div>
            )}
          </Panel>

          <Panel
            title="Known upcoming events"
            subtitle="Scheduled cycle anchors and world events"
            icon={<CalendarClock className="size-4" aria-hidden />}
            tone="lavender-dim"
          >
            {upcoming.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No scheduled upcoming events are listed. Known events appear from the world
                calendar templates.
              </p>
            ) : (
              <ul className="space-y-1.5">
                {upcoming.map((event) => {
                  const started = event.starts_at_ms <= worldNow
                  const ended = event.ends_at_ms <= worldNow && event.ends_at_ms > 0
                  return (
                    <li
                      key={event.template_id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-xs"
                    >
                      <div className="min-w-0">
                        <p className="flex flex-wrap items-center gap-1.5 font-display text-xs font-semibold text-text">
                          {event.name}
                          <Badge tone="outline">{humanizeKey(event.kind)}</Badge>
                        </p>
                        <p className="mt-0.5 line-clamp-1 text-[11px] text-text3">
                          {event.description || 'Scheduled world event'}
                        </p>
                        <p className="num mt-0.5 text-[10px] text-text3">
                          {event.starts_at_ms > 0 ? formatWorldTime(event.starts_at_ms) : 'Rolling schedule'}
                          {(event.period_days ?? 0) > 0 ? ` · every ${event.period_days}d` : ''}
                        </p>
                      </div>
                      <div className="shrink-0 text-right">
                        {ended ? (
                          <Badge tone="neutral">Ended</Badge>
                        ) : started && event.ends_at_ms > worldNow ? (
                          <span className="inline-flex flex-col items-end">
                            <span className="text-micro tracking-wide text-text3 uppercase">Active</span>
                            <Countdown targetMs={event.ends_at_ms} nowMs={worldNow} className="font-semibold text-lavender" />
                          </span>
                        ) : event.starts_at_ms > 0 ? (
                          <span className="inline-flex flex-col items-end">
                            <span className="text-micro tracking-wide text-text3 uppercase">Starts in</span>
                            <Countdown targetMs={event.starts_at_ms} nowMs={worldNow} className="font-semibold text-lavender-dim" />
                          </span>
                        ) : (
                          <span className="text-[10px] text-text3">Recurring</span>
                        )}
                      </div>
                    </li>
                  )
                })}
              </ul>
            )}
          </Panel>
        </div>

        <div className="space-y-4">
          <Panel
            title="Rumour mill"
            subtitle="Credibility tiers move as rumours resolve or get denied"
            icon={<Radio className="size-4" aria-hidden />}
          >
            {rumors.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No rumours filed yet — new speculation appears each game day.
              </p>
            ) : (
              <ul className="space-y-2.5">
                {rumors.map((rumor) => (
                  <li key={rumor.id} className="rounded-card border border-line bg-bg/40 p-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge tone={credibilityTone(rumor.credibility_tier)}>
                          {credibilityLabel(rumor.credibility_tier)} ·{' '}
                          {formatPercentBps(rumor.credibility_bps, { signed: false, decimals: 0 })}
                        </Badge>
                        <Badge tone={rumor.status === 'open' ? 'warn' : 'neutral'}>
                          {humanizeKey(rumor.status)}
                        </Badge>
                        <Badge tone="outline">{humanizeKey(rumor.topic)}</Badge>
                      </div>
                      <span className="num text-[10px] text-text3">
                        {formatWorldTime(rumor.created_at_ms)}
                      </span>
                    </div>
                    <p className="mt-1.5 font-display text-xs font-semibold text-text">
                      {rumor.headline}
                    </p>
                    {rumor.body && (
                      <p className="mt-1 text-[11px] leading-relaxed text-text2">{rumor.body}</p>
                    )}
                    <div className="mt-2 flex items-center gap-2">
                      <span className="text-micro tracking-wide text-text3 uppercase">Credibility</span>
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
                        className="flex-1"
                      />
                      <span className="num w-10 text-right text-[10px] text-text2">
                        {formatPercentBps(rumor.credibility_bps, { signed: false, decimals: 0 })}
                      </span>
                    </div>
                    <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                      {rumor.target_sku && (
                        <Link
                          to={`/market/${encodeURIComponent(rumor.target_sku)}`}
                          className="text-lavender-dim hover:underline"
                          title={`${itemDisplayName({ name: rumorLookup.get(rumor.target_sku)?.name, sku: rumor.target_sku })} · ${rumor.target_sku}`}
                        >
                          {itemDisplayName({ name: rumorLookup.get(rumor.target_sku)?.name, sku: rumor.target_sku })}
                        </Link>
                      )}
                      {rumor.target_category && (
                        <Badge tone="outline">{humanizeKey(rumor.target_category)}</Badge>
                      )}
                      {rumor.resolved_at_ms != null && (
                        <span className="num">
                          resolved {formatWorldTime(rumor.resolved_at_ms)}
                        </span>
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </Panel>

          <Panel
            title="League & season countdowns"
            subtitle="Trader league week and season boundaries"
            icon={<Trophy className="size-4" aria-hidden />}
            tone="lavender"
            action={
              <Link
                to="/portfolio?tab=league"
                className="text-[11px] text-lavender-dim hover:underline"
              >
                Open League
              </Link>
            }
          >
            {leagueQuery.isLoading && !league ? (
              <SkeletonRows rows={3} label="Loading upcoming events…" />
            ) : league ? (
              <div className="grid gap-2 sm:grid-cols-2">
                <CountdownCard
                  label={`Season ${league.season_index + 1} · week ${league.season_week + 1}/${league.season_weeks}`}
                  targetMs={league.week_ends_at_ms}
                  nowMs={worldNow}
                  caption="Week settlement"
                  icon={<Gauge className="size-3.5" aria-hidden />}
                />
                <CountdownCard
                  label={`Season ends · ${league.weeks_remaining_in_season} week${league.weeks_remaining_in_season === 1 ? '' : 's'} left`}
                  targetMs={league.season_ends_at_ms}
                  nowMs={worldNow}
                  caption="Season trophies & promotion"
                  icon={<Trophy className="size-3.5" aria-hidden />}
                />
                <div className="rounded-card border border-line bg-bg/40 px-3 py-2.5 sm:col-span-2">
                  <p className="flex items-center gap-1.5 text-[10px] tracking-wide text-text3 uppercase">
                    <Activity className="size-3.5 text-lavender-dim" aria-hidden /> League status
                  </p>
                  <p className="mt-1 text-xs text-text2">
                    {league.joined && league.membership
                      ? `You are competing in ${league.membership.division_name} · ${league.current_tables.find((table) => table.division_id === league.membership?.division_id)?.rows.length ?? 0} participants this week.`
                      : 'You are not in a league yet. Join from Portfolio → League to enter a division matched to your net worth tier.'}
                  </p>
                  <p className="num mt-1 text-[10px] text-text3">
                    Score = ΔNetWorth − external inflows · no entry fee ·{' '}
                    <Link to="/portfolio?tab=league" className="text-lavender-dim hover:underline">
                      view divisions & rewards
                    </Link>
                  </p>
                </div>
              </div>
            ) : (
              <p className="text-xs text-text3">League schedule unavailable.</p>
            )}
          </Panel>
        </div>
      </div>
    </div>
  )
}

function CountdownCard({
  label,
  targetMs,
  nowMs,
  caption,
  icon,
}: {
  label: string
  targetMs: number
  nowMs: number
  caption: string
  icon: ReactNode
}) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-1 text-base font-bold text-lavender')}>
        <Countdown targetMs={targetMs} nowMs={nowMs} className="text-base font-bold text-lavender" />
      </p>
      <p className="mt-0.5 flex items-center gap-1 text-[10px] text-text3">
        {icon} {caption}
      </p>
    </div>
  )
}
