import { useMemo, useState } from 'react'
import {
  Award,
  CalendarClock,
  LogIn,
  LogOut,
  Shield,
  Trophy,
  Users,
} from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { DivisionMetaView } from '../../api/types'
import {
  useLeague,
  useLeagueJoin,
  useLeagueLeave,
} from '../../hooks/portfolioQueries'
import { useMe } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatDrawdownBps, leagueStatusTone } from '../../lib/league'
import { formatSignedUsd, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Countdown } from '../ui/Countdown'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { useToast } from '../ui/ToastContext'

function RewardList({ division }: { division: DivisionMetaView }) {
  if (division.reward_table.length === 0) {
    return <p className="text-[11px] text-text3">Prestige, badge and Gazette mention.</p>
  }
  return (
    <ul className="space-y-1 text-[11px]">
      {division.reward_table.map((tier) => (
        <li key={tier.tier} className="flex flex-wrap items-start gap-1.5">
          <Badge tone="gold" className="px-1.5 py-0 text-[9px]">
            {humanizeKey(tier.tier)}
          </Badge>
          <span className="text-text2">{tier.rewards.join(' · ')}</span>
        </li>
      ))}
    </ul>
  )
}

export function LeagueTab() {
  const leagueQuery = useLeague(true)
  const meQuery = useMe(true)
  const joinMutation = useLeagueJoin()
  const leaveMutation = useLeagueLeave()
  const worldNow = useWorldNow()
  const toast = useToast()
  const [confirmJoin, setConfirmJoin] = useState(false)
  const [confirmLeave, setConfirmLeave] = useState(false)

  const league = leagueQuery.data
  const membership = league?.membership ?? null
  const joined = Boolean(league?.joined && membership)
  const profileId = meQuery.data?.id

  const division = useMemo(
    () =>
      league?.divisions.find((entry) => entry.id === membership?.division_id) ??
      league?.divisions.find((entry) => entry.id === 'bronze') ??
      league?.divisions[0],
    [league?.divisions, membership?.division_id],
  )
  const currentTable = useMemo(
    () =>
      membership
        ? (league?.current_tables ?? []).find((table) => table.division_id === membership.division_id) ?? null
        : null,
    [league?.current_tables, membership],
  )
  const lastSettled = useMemo(() => {
    if (!membership || !league?.last_settled_week) return null
    return league.last_settled_week.divisions[membership.division_id] ?? null
  }, [league?.last_settled_week, membership])
  const completedSeasons = useMemo(
    () => (league?.seasons ?? []).filter((season) => season.completed).slice().reverse(),
    [league?.seasons],
  )

  const join = () => {
    joinMutation.mutate(undefined, {
      onSuccess: (data) => {
        toast.success(
          `Joined the league in ${data.membership.division_name}. Your first week starts immediately.`,
          'League joined',
        )
        setConfirmJoin(false)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not join league')
        setConfirmJoin(false)
      },
    })
  }

  const leave = () => {
    leaveMutation.mutate(undefined, {
      onSuccess: () => {
        toast.info(
          'Left the league. Mid-week leave is unranked with no penalty; you can rejoin any time.',
          'League left',
        )
        setConfirmLeave(false)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not leave league')
        setConfirmLeave(false)
      },
    })
  }

  if (leagueQuery.isLoading && !league) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} />
      </div>
    )
  }
  if (leagueQuery.isError && !league) {
    return (
      <ErrorState
        error={leagueQuery.error}
        title="League unavailable"
        onRetry={() => void leagueQuery.refetch()}
      />
    )
  }
  if (!league) {
    return null
  }

  if (!joined || !membership) {
    return (
      <div className="space-y-4">
        <section className="relative overflow-hidden rounded-panel border border-gold/25 bg-surface shadow-card">
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0"
            style={{
              background:
                'radial-gradient(60% 130% at 4% 0%, rgba(245,196,81,0.18), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(57,208,195,0.1), transparent 62%)',
            }}
          />
          <div className="relative grid gap-5 p-5 lg:grid-cols-[minmax(0,1fr)_320px] lg:items-center">
            <div>
              <p className="micro-label text-gold/80">Trader League · optional competition</p>
              <h2 className="mt-1.5 font-display text-2xl font-bold tracking-tight text-text">
                Prove your trading skill, not your voucher codes.
              </h2>
              <p className="mt-2 max-w-2xl text-xs leading-relaxed text-text2">
                Join a division of 20–30 traders and bot firms matched to your net-worth tier. Each
                week is scored on real trading performance —{' '}
                <span className="num text-text">League Score = ΔNetWorth − ExternalInflows</span> —
                with ROI, drawdown and activity shown as supporting stats. League play is free,
                optional and never blocks any mechanic.
              </p>
              <div className="mt-3 flex flex-wrap gap-1.5">
                <Badge tone="gold">8-week seasons</Badge>
                <Badge tone="cyan">Top ~25% promote · bottom ~20% demote</Badge>
                <Badge tone="neutral">Inactive status keeps your division</Badge>
                <Badge tone="neutral">Cosmetic &amp; optional credit rewards</Badge>
              </div>
            </div>
            <div className="rounded-card border border-gold/25 bg-bg/50 p-4">
              <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-gold">
                <Trophy className="size-4" aria-hidden /> Ready to enter?
              </p>
              <p className="mt-1.5 text-[11px] leading-relaxed text-text2">
                You will be placed in the division matching your current net worth tier. Mid-week
                leave is unranked with no penalty, and rejoining is allowed in a future week.
              </p>
              <Button
                variant="primary"
                fullWidth
                className="mt-3"
                onClick={() => setConfirmJoin(true)}
                leftIcon={<LogIn className="size-4" />}
              >
                Join league
              </Button>
              <p className="mt-2 text-center text-[10px] text-text3">
                No entry fee · no cash cost · no penalty for declining
              </p>
            </div>
          </div>
        </section>

        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-gold">
              <Shield className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Divisions &amp; rewards</h2>
              <p className="text-[11px] text-text3">
                Six divisions · promotion and demotion at every weekly settlement · season titles
              </p>
            </div>
          </header>
          <div className="grid gap-3 p-4 md:grid-cols-2 xl:grid-cols-3">
            {league.divisions.map((entry) => (
              <article
                key={entry.id}
                className="rounded-card border border-line bg-bg/35 p-3.5"
                style={{ borderTopColor: entry.color, borderTopWidth: 2 }}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="flex items-center gap-2 font-display text-sm font-semibold text-text">
                    <span
                      className="size-2.5 rounded-full"
                      style={{ backgroundColor: entry.color }}
                      aria-hidden
                    />
                    {entry.name}
                  </p>
                  <Badge tone="neutral" mono>
                    {entry.cohort_min}–{entry.cohort_max} traders
                  </Badge>
                </div>
                <p className="mt-1 text-[10px] text-text3 uppercase">
                  Division {entry.order} · {humanizeKey(entry.id)}
                </p>
                <div className="mt-2.5">
                  <p className="mb-1 text-[9px] tracking-wide text-text3 uppercase">Rewards preview</p>
                  <RewardList division={entry} />
                </div>
              </article>
            ))}
          </div>
        </section>

        <div className="grid gap-4 lg:grid-cols-2">
          <Panel title="How scoring works" icon={<Award className="size-4" aria-hidden />}>
            <ul className="space-y-2 text-[11px] leading-relaxed text-text2">
              <li>
                <span className="font-medium text-text">League Score</span> = change in net worth over
                the week (FVM marks − debt) minus external inflows (starting balances, codes, cash
                rewards, sponsor grants).
              </li>
              <li>
                <span className="font-medium text-text">Quiet Desk profits count</span> toward your
                score, but private deal details are never published in tables or the Gazette.
              </li>
              <li>
                <span className="font-medium text-text">Tie-breakers</span>: higher liquidation value,
                then smaller drawdown, then earlier achievement of the score.
              </li>
              <li>
                <span className="font-medium text-text">Inactive status</span> applies when you take no
                actions during a week — you keep your division and return next week without penalty.
              </li>
            </ul>
          </Panel>
          <Panel title="Season history" icon={<CalendarClock className="size-4" aria-hidden />}>
            {completedSeasons.length === 0 ? (
              <EmptyState
                title="No completed seasons yet"
                description={`Season ${league.season_index + 1} is in progress (week ${league.season_week + 1} of ${league.season_weeks}). Champions and season standings appear here once the 8-week season settles.`}
              />
            ) : (
              <ul className="space-y-2">
                {completedSeasons.slice(0, 4).map((season) => (
                  <li key={season.season_index} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <p className="font-display text-xs font-semibold text-text">
                        Season {season.season_index + 1}
                      </p>
                      <span className="num text-[10px] text-text3">
                        {season.completed_at_ms ? formatWorldTime(season.completed_at_ms) : 'Completed'}
                      </span>
                    </div>
                    <ul className="mt-1.5 space-y-1 text-[11px]">
                      {Object.values(season.champions).map((champion) => (
                        <li key={champion.division_id} className="flex items-center justify-between gap-2">
                          <span className="text-text2">
                            {league.divisions.find((entry) => entry.id === champion.division_id)?.name ??
                              humanizeKey(champion.division_id)}
                            : <span className="font-medium text-text">{champion.name}</span>
                          </span>
                          <span className="num text-text3">{formatUsd(champion.points_cents)}</span>
                        </li>
                      ))}
                    </ul>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>

        <ConfirmDialog
          open={confirmJoin}
          onClose={() => setConfirmJoin(false)}
          onConfirm={join}
          title="Join the Trader League?"
          description="You will enter the division matched to your current net worth tier. Weekly settlement runs at every game-week boundary; leaving mid-week is unranked with no penalty."
          confirmLabel="Join league"
          loading={joinMutation.isPending}
        >
          <div className="rounded-card border border-line bg-bg/45 p-3 text-[11px] leading-relaxed text-text2">
            External inflows are excluded from League Score, so voucher codes and cash rewards never
            inflate your rank. Rewards are cosmetic titles, badges and optional Armory Credits.
          </div>
        </ConfirmDialog>
      </div>
    )
  }

  const myRow = currentTable?.rows.find((row) => row.participant_id === profileId) ?? null
  const rank = myRow?.rank ?? membership.current_row?.rank ?? null

  return (
    <div className="space-y-4">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background: `radial-gradient(60% 130% at 4% 0%, ${membership.division_color}33, transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(57,208,195,0.1), transparent 62%)`,
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span
              className="flex size-12 shrink-0 items-center justify-center rounded-2xl border text-lg font-bold text-white shadow-card"
              style={{
                borderColor: `${membership.division_color}66`,
                background: `linear-gradient(140deg, ${membership.division_color} 0%, #0b0e12 130%)`,
              }}
              aria-hidden
            >
              {membership.division_name.slice(0, 1)}
            </span>
            <div>
              <p className="micro-label text-gold/80">Trader League</p>
              <h2 className="mt-1 flex flex-wrap items-center gap-2 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                {membership.division_name}
                <Badge tone="gold">Season {membership.season_index + 1}</Badge>
                <Badge tone="cyan">
                  Week {league.season_week + 1} / {league.season_weeks}
                </Badge>
              </h2>
              <p className="mt-1 text-xs leading-relaxed text-text2">
                {rank != null ? `You are ranked #${rank} this week.` : 'You are provisionally ranked this week.'}{' '}
                Joined week {membership.joined_week + 1} · {league.weeks_remaining_in_season} week
                {league.weeks_remaining_in_season === 1 ? '' : 's'} left in the season.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="neutral" mono>
                  Score = ΔNetWorth − ExternalInflows
                </Badge>
                <Badge tone="neutral">Week ends in</Badge>
                <Countdown
                  targetMs={league.week_ends_at_ms}
                  nowMs={worldNow}
                  className="font-semibold text-text"
                />
                <Badge tone="neutral">Season ends in</Badge>
                <Countdown
                  targetMs={league.season_ends_at_ms}
                  nowMs={worldNow}
                  className="font-semibold text-gold"
                />
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setConfirmLeave(true)}
              leftIcon={<LogOut className="size-3.5" />}
            >
              Leave league
            </Button>
          </div>
        </div>
      </section>

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_320px] xl:items-start">
        <div className="space-y-4">
          <section className="panel-surface overflow-hidden">
            <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
              <div className="flex items-center gap-2.5">
                <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-cyan">
                  <Users className="size-4" aria-hidden />
                </span>
                <div>
                  <h2 className="font-display text-sm font-semibold text-text">
                    {membership.division_name} · this week
                  </h2>
                  <p className="text-[11px] text-text3">
                    Provisional standings until weekly settlement · scores exclude external inflows
                  </p>
                </div>
              </div>
              <Badge tone="neutral" mono>
                {currentTable?.rows.length ?? 0} participants
              </Badge>
            </header>
            {!currentTable || currentTable.rows.length === 0 ? (
              <div className="p-4">
                <EmptyState
                  title="Standings appear on the next tick"
                  description="Current-week tables are computed from membership snapshots at the start of the week. Wait for the next simulation tick."
                />
              </div>
            ) : (
              <>
                <Table>
                  <THead>
                    <TR>
                      <TH>#</TH>
                      <TH>Trader</TH>
                      <TH>Type</TH>
                      <TH className="text-right">Score</TH>
                      <TH className="text-right">Δ Net worth</TH>
                      <TH>Status</TH>
                      <TH>Note</TH>
                    </TR>
                  </THead>
                  <TBody>
                    {currentTable.rows.map((row) => {
                      const isMe = row.participant_id === profileId
                      return (
                        <TR key={row.participant_id} className={cn(isMe && 'bg-gold/[0.07]')}>
                          <TD className="num">
                            <span
                              className={cn(
                                'inline-flex size-6 items-center justify-center rounded-lg border text-[11px] font-bold',
                                row.rank === 1
                                  ? 'border-gold/40 bg-gold/15 text-gold'
                                  : 'border-line bg-raised text-text2',
                              )}
                            >
                              {row.rank}
                            </span>
                          </TD>
                          <TD>
                            <span className="flex items-center gap-1.5 font-medium text-text">
                              {row.name}
                              {isMe && (
                                <Badge tone="gold" className="px-1.5 py-0 text-[9px]">
                                  You
                                </Badge>
                              )}
                            </span>
                          </TD>
                          <TD>
                            <Badge tone={row.participant_type === 'profile' ? 'cyan' : 'warn'}>
                              {row.participant_type === 'profile' ? 'Profile' : 'Bot firm'}
                            </Badge>
                          </TD>
                          <TD className="num text-right font-semibold text-text">
                            {formatSignedUsd(row.score_cents)}
                          </TD>
                          <TD className="num text-right text-text2">
                            {formatSignedUsd(row.delta_net_worth_cents)}
                          </TD>
                          <TD>
                            <Badge tone={leagueStatusTone(row.status)}>
                              {humanizeKey(row.status)}
                            </Badge>
                          </TD>
                          <TD className="max-w-[180px] truncate text-[10px] text-text3">
                            {row.status_note || '—'}
                          </TD>
                        </TR>
                      )
                    })}
                  </TBody>
                </Table>
                <p className="border-t border-line px-4 py-2 text-[10px] text-text3">
                  Current table rows follow the Gazette league table shape (rank, score, ΔNetWorth,
                  status). ROI and drawdown are published in the settled-week view below.
                </p>
              </>
            )}
          </section>

          {lastSettled && lastSettled.rows.length > 0 && (
            <section className="panel-surface overflow-hidden">
              <header className="border-b border-line px-4 py-3">
                <h2 className="font-display text-sm font-semibold text-text">
                  Last settled week · {membership.division_name}
                </h2>
                <p className="text-[11px] text-text3">
                  Week {league.last_settled_week?.week_index ?? '—'} final rows with drawdown, actions
                  and external inflows
                </p>
              </header>
              <Table>
                <THead>
                  <TR>
                    <TH>#</TH>
                    <TH>Trader</TH>
                    <TH>Status</TH>
                    <TH className="text-right">Score</TH>
                    <TH className="text-right">Δ Net worth</TH>
                    <TH className="text-right">External inflows</TH>
                    <TH className="text-right">Drawdown</TH>
                    <TH className="text-right">Actions</TH>
                    <TH>Note</TH>
                  </TR>
                </THead>
                <TBody>
                  {lastSettled.rows.slice(0, 30).map((row) => (
                    <TR key={row.participant_id}>
                      <TD className="num">{row.rank}</TD>
                      <TD className="text-[11px] font-medium text-text">{row.name}</TD>
                      <TD>
                        <Badge tone={leagueStatusTone(row.status)}>
                          {humanizeKey(row.status)}
                        </Badge>
                      </TD>
                      <TD className="num text-right">{formatSignedUsd(row.score_cents)}</TD>
                      <TD className="num text-right">{formatSignedUsd(row.delta_net_worth_cents)}</TD>
                      <TD className="num text-right text-text3">
                        {formatUsd(row.external_inflows_cents)}
                      </TD>
                      <TD className="num text-right">{formatDrawdownBps(row.drawdown_bps)}</TD>
                      <TD className="num text-right">{row.actions}</TD>
                      <TD className="text-[10px] text-text3">
                        {lastSettled.promotions.includes(row.participant_id)
                          ? 'Promoted'
                          : lastSettled.demotions.includes(row.participant_id)
                            ? 'Demoted'
                            : '—'}
                      </TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
              <p className="border-t border-line px-4 py-2 text-[10px] text-text3">
                LTV figures and credit debt reduce net worth in the settled snapshot; liquidated
                positions reflect public valuations only.
              </p>
            </section>
          )}

          <Panel
            title="Your weekly snapshot"
            subtitle="Week-start baseline used for your score"
            icon={<CalendarClock className="size-4" aria-hidden />}
          >
            {membership.current_snapshot ? (
              <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-3">
                <SnapshotStat label="Start net worth" value={formatUsd(membership.current_snapshot.net_worth_cents)} />
                <SnapshotStat label="Start external inflows" value={formatUsd(membership.current_snapshot.external_inflow_cents)} />
                <SnapshotStat label="Peak net worth" value={formatUsd(membership.current_snapshot.peak_net_worth_cents)} />
                <SnapshotStat label="Low net worth" value={formatUsd(membership.current_snapshot.low_net_worth_cents)} />
                <SnapshotStat label="Liquidation value proxy" value={formatUsd(membership.current_snapshot.liquidation_value_cents)} />
              </div>
            ) : (
              <p className="text-[11px] text-text3">Snapshot initializes on the next tick.</p>
            )}
            <p className="mt-2 text-[10px] leading-relaxed text-text3">
              Snapshot week {membership.current_snapshot?.week_index ?? '—'} ·{" "}
              {membership.current_snapshot
                ? formatWorldTime(membership.current_snapshot.snapshot_at_ms)
                : 'pending'}
            </p>
          </Panel>
        </div>

        <div className="space-y-4">
          {division && (
            <Panel
              title="Rewards preview"
              subtitle={`${division.name} · cohort ${division.cohort_min}–${division.cohort_max}`}
              icon={<Trophy className="size-4" aria-hidden />}
              tone="gold"
            >
              <RewardList division={division} />
              <p className="mt-2 text-[10px] leading-relaxed text-text3">
                Rewards are granted once at weekly/season settlement and never raise future League
                Scores. Vault Elite champions earn the Vault Champion title.
              </p>
            </Panel>
          )}

          <Panel
            title="Your trophies"
            subtitle={`${league.trophies.length} award${league.trophies.length === 1 ? '' : 's'} earned`}
            icon={<Award className="size-4" aria-hidden />}
          >
            {league.trophies.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-[11px] text-text3">
                No trophies yet. Finish high in your division or claim a Vault Elite season
                championship to earn permanent awards.
              </p>
            ) : (
              <ul className="space-y-2">
                {league.trophies.map((trophy, index) => (
                  <li
                    key={`${trophy.season_index}-${trophy.division_id}-${index}`}
                    className="rounded-card border border-gold/25 bg-gold/[0.05] px-3 py-2.5 text-xs"
                  >
                    <p className="flex items-center gap-1.5 font-display font-semibold text-gold">
                      <Trophy className="size-3.5" aria-hidden /> {trophy.title}
                    </p>
                    <p className="num mt-0.5 text-[10px] text-text3">
                      Season {trophy.season_index + 1} ·{' '}
                      {formatWorldTime(trophy.awarded_at_ms)}
                    </p>
                  </li>
                ))}
              </ul>
            )}
          </Panel>

          <Panel
            title="Season history"
            subtitle="Completed seasons and champions"
            icon={<Shield className="size-4" aria-hidden />}
          >
            {completedSeasons.length === 0 ? (
              <p className="text-[11px] text-text3">
                Season {league.season_index + 1} in progress — no champions crowned yet.
              </p>
            ) : (
              <ul className="space-y-2">
                {completedSeasons.slice(0, 3).map((season) => (
                  <li key={season.season_index} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                    <p className="font-display text-xs font-semibold text-text">
                      Season {season.season_index + 1}
                    </p>
                    <ul className="mt-1 space-y-1 text-[11px]">
                      {Object.values(season.champions).map((champion) => (
                        <li key={champion.division_id} className="flex justify-between gap-2">
                          <span className="text-text2">
                            {league.divisions.find((entry) => entry.id === champion.division_id)?.name ??
                              humanizeKey(champion.division_id)}
                            : <span className="text-text">{champion.name}</span>
                          </span>
                          <span className="num text-text3">{formatUsd(champion.points_cents)}</span>
                        </li>
                      ))}
                    </ul>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      </div>

      <ConfirmDialog
        open={confirmLeave}
        onClose={() => setConfirmLeave(false)}
        onConfirm={leave}
        title="Leave the Trader League?"
        description="Leaving mid-week marks you Unranked for this week with no penalty. Your trophies and season history stay on your profile, and you can rejoin later."
        confirmLabel="Leave league"
        variant="danger"
        loading={leaveMutation.isPending}
      />
    </div>
  )
}

function SnapshotStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
