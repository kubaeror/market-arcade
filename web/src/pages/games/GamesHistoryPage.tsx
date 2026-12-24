import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowLeft, History, RefreshCw } from 'lucide-react'

import { isApiError } from '../../api/client'
import type { GameHistoryPage as GameHistoryPageModel, GameRecord } from '../../api/games'
import { useGameCaseNames, useGameHistory, useGameStats } from '../../hooks/gamesQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  gameFamilyLabel,
  gamePoolLabel,
  gameRarityLabel,
} from '../../lib/gameFilters'
import {
  formatDateTime,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
} from '../../lib/format'
import { decodeCompactOutcome, resolveCaseName } from '../../lib/gameReplay'
import { itemDisplayName } from '../../lib/skuDisplay'
import { GameFeedPanel } from '../../components/games/GameFeedPanel'
import { GameReplayPanel } from '../../components/games/GameReplayPanel'
import { GameStatsPanel } from '../../components/games/GameStatsPanel'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'
import { Skeleton } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../../components/ui/States'

const HISTORY_PAGE_SIZE = 20

function recordKindLabel(kind: GameRecord['kind']): string {
  if (kind === 'case_open') return 'Case open'
  if (kind === 'upgrade') return 'Upgrader'
  return 'Case battle'
}

function collectRecordSkus(record: GameRecord): string[] {
  const skus: string[] = []
  if (record.kind === 'case_open') {
    for (const tuple of record.outcomes) skus.push(decodeCompactOutcome(tuple).sku)
  } else if (record.kind === 'upgrade') {
    for (const input of record.input_summaries) skus.push(input.sku)
    for (const step of record.steps) skus.push(step.target_sku)
    if (record.delivered) skus.push(decodeCompactOutcome(record.delivered).sku)
  } else {
    for (const seat of record.seats) {
      for (const entry of seat.outcomes) skus.push(decodeCompactOutcome(entry.outcome).sku)
    }
  }
  return skus
}

function RecordSummary({
  record,
  lookup,
  caseNames,
  onReplay,
}: {
  record: GameRecord
  lookup: ReadonlyMap<string, { name: string; image: string }>
  caseNames: ReadonlyMap<string, string>
  onReplay: (record: GameRecord) => void
}) {
  const nameFor = (sku: string) =>
    itemDisplayName({ name: lookup.get(sku)?.name, sku })
  return (
    <article
      data-testid="game-history-record"
      data-record-id={record.id}
      data-kind={record.kind}
      className="min-w-0 space-y-2 rounded-panel border border-line bg-surface p-3 shadow-card"
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone="lavender-dim">{recordKindLabel(record.kind)}</Badge>
            <span className="num text-[11px] text-text2">{record.id}</span>
            <span className="num text-[10px] text-text3">serial {record.serial}</span>
          </div>
          <p className="num mt-1 text-[10px] text-text3">
            {formatDateTime(record.at_ms)} · world {formatWorldTime(record.world_time_ms)}
          </p>
        </div>
        <Button
          variant="secondary"
          size="xs"
          onClick={() => onReplay(record)}
          aria-label={`Replay ${record.id}`}
        >
          <History className="size-3" aria-hidden /> Replay
        </Button>
      </header>

      {record.kind === 'case_open' && (
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-1.5 text-xs">
            <span className="font-semibold text-text">
              {record.qty} × {resolveCaseName(record.case_id, caseNames)}
            </span>
            <span className="num text-[10px] text-text3">{record.case_id}</span>
            <Badge tone="outline">{gameFamilyLabel(record.family)}</Badge>
            <Badge tone="neutral">{gameRarityLabel(record.rarity)}</Badge>
            <Badge tone="neutral">{gamePoolLabel(record.pool_type)}</Badge>
          </div>
          <div className="num flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-text3">
            <span>Cost {formatUsd(record.total_cost_cents)}</span>
            <span className="text-profit">
              Est. value {formatUsd(record.total_estimated_value_cents)}
            </span>
            <span>Best {formatUsd(record.best_value_cents)}</span>
            <span>Big pulls {record.big_pull_count}</span>
          </div>
          <ul className="flex flex-wrap gap-1.5">
            {record.outcomes.slice(0, 12).map((tuple, index) => {
              const outcome = decodeCompactOutcome(tuple)
              return (
                <li
                  key={`${outcome.item_id}:${index}`}
                  className="flex min-w-0 max-w-full items-center gap-1.5 rounded-full border border-line bg-bg/40 px-2 py-0.5 text-[10px] text-text2"
                  title={outcome.sku}
                >
                  <span className="max-w-[160px] truncate">{nameFor(outcome.sku)}</span>
                  <span className="num text-text3">roll {outcome.roll_bps} bps</span>
                  <span className="num font-semibold text-text">
                    {formatUsd(outcome.estimated_value_cents)}
                  </span>
                </li>
              )
            })}
            {record.outcomes.length > 12 && (
              <li className="num text-[10px] text-text3">
                +{record.outcomes.length - 12} more outcomes
              </li>
            )}
          </ul>
        </div>
      )}

      {record.kind === 'upgrade' && (
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone={record.won ? 'profit' : 'loss'}>{record.won ? 'Won' : 'Lost'}</Badge>
            <span className="num text-[11px] text-text3">
              stake {formatUsd(record.stake_value_cents)} · basis{' '}
              {formatUsd(record.consumed_basis_cents)}
            </span>
            {record.delivered_actual_value_cents != null && (
              <span className="num text-[11px] text-profit">
                delivered {formatUsd(record.delivered_actual_value_cents)}
              </span>
            )}
          </div>
          <ul className="space-y-1">
            {record.steps.map((step) => (
              <li
                key={step.step}
                className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line/60 bg-bg/30 px-2 py-1 text-[11px]"
              >
                <span className="min-w-0 text-text2">
                  Step {step.step} · {nameFor(step.target_sku)} · chance {step.chance_bps} bps
                </span>
                <span className="num shrink-0 text-text3">
                  roll {step.roll_bps != null ? `${step.roll_bps} bps` : '—'} ·{' '}
                  {step.won == null ? 'not attempted' : step.won ? 'Won' : 'Lost'}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}

      {record.kind === 'battle' && (
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone="lavender">{record.mode === 'highest' ? 'Highest' : 'Underdog'}</Badge>
            <Badge tone="outline">Winner: Seat {record.winner_seat}</Badge>
            <span className="num text-[11px] text-text3">
              fee {formatUsd(record.entry_fee_cents)} · net{' '}
              {formatSignedUsd(record.player_net_cents)}
            </span>
          </div>
          <p className="text-[11px] text-text3" title={record.case_ids.join(' · ')}>
            Cases {record.case_ids.map((caseId) => resolveCaseName(caseId, caseNames)).join(' · ')}{' '}
            · {record.seats.length} seats
          </p>
          <p className="text-[11px] text-text2">
            {record.seats.map((seat) => `Seat ${seat.seat_index}: ${seat.actor_name}`).join(' · ')}
          </p>
        </div>
      )}
    </article>
  )
}

/** Session game history with cursor pagination, stats cards, public live feed
 * and read-only replay. Remains readable when the games artifact is absent. */
export function GamesHistoryPage() {
  const [cursors, setCursors] = useState<Array<string | undefined>>([undefined])
  const [pagesByCursor, setPagesByCursor] = useState<Record<string, GameHistoryPageModel>>({})
  const [replayRecord, setReplayRecord] = useState<GameRecord | null>(null)

  const activeCursor = cursors[cursors.length - 1]
  const activeKey = activeCursor ?? '__first__'
  const historyQuery = useGameHistory({ cursor: activeCursor, limit: HISTORY_PAGE_SIZE })
  const statsQuery = useGameStats()
  const caseNames = useGameCaseNames()
  const activePage = historyQuery.data ?? null

  const orderedKeys = useMemo(() => cursors.map((cursor) => cursor ?? '__first__'), [cursors])
  const records = useMemo(() => {
    const merged: GameRecord[] = []
    const seen = new Set<string>()
    for (const key of orderedKeys) {
      const page = key === activeKey ? (activePage ?? pagesByCursor[key]) : pagesByCursor[key]
      for (const item of page?.items ?? []) {
        if (!seen.has(item.id)) {
          seen.add(item.id)
          merged.push(item)
        }
      }
    }
    return merged
  }, [activeKey, activePage, orderedKeys, pagesByCursor])

  const nextCursor = activePage?.next_cursor ?? null
  const historySkus = useMemo(
    () => [...new Set(records.flatMap(collectRecordSkus))],
    [records],
  )
  const lookup = useSkuLookup(historySkus)

  const authError =
    (isApiError(historyQuery.error) &&
      (historyQuery.error.status === 401 || historyQuery.error.status === 403)) ||
    (isApiError(statsQuery.error) &&
      (statsQuery.error.status === 401 || statsQuery.error.status === 403))

  const historyRefreshError =
    historyQuery.isError && (pagesByCursor.__first__ != null || records.length > 0)
      ? historyQuery.error
      : null

  const loadMore = () => {
    if (!nextCursor || !activePage || historyQuery.isFetching) {
      return
    }
    setPagesByCursor((previous) => ({ ...previous, [activeKey]: activePage }))
    setCursors((previous) => [...previous, nextCursor])
  }

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <nav aria-label="Breadcrumb" className="mb-1 text-[11px] text-text3">
            <Link to="/games" className="inline-flex items-center gap-1 text-text2 hover:text-lavender">
              <ArrowLeft className="size-3.5" aria-hidden /> Games
            </Link>
          </nav>
          <h1 className="flex items-center gap-2 font-display text-2xl font-extrabold tracking-tight text-white">
            <History className="size-6 text-lavender" aria-hidden /> Game history &amp; feed
          </h1>
          <p className="mt-1 max-w-3xl text-xs text-text2">
            Per-profile session history with compact audit replay, lifetime and derived season
            stats, and the public live-drop feed. History stays readable without a games artifact.
          </p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => {
            void historyQuery.refetch()
            void statsQuery.refetch()
          }}
        >
          Refresh
        </Button>
      </header>

      <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
        <div className="min-w-0 space-y-4">
          {statsQuery.isLoading && !statsQuery.data && !authError ? (
            <Skeleton className="h-56 w-full rounded-panel" />
          ) : statsQuery.data ? (
            <GameStatsPanel stats={statsQuery.data} />
          ) : statsQuery.isError && !authError ? (
            <InlineError
              error={statsQuery.error}
              onRetry={() => void statsQuery.refetch()}
            />
          ) : null}

          <section aria-label="Session game history" className="min-w-0 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="font-display text-sm font-semibold text-text">Your game history</h2>
              {records.length > 0 && (
                <span className="num text-[11px] text-text3">
                  {records.length} loaded · newest first · max {HISTORY_PAGE_SIZE} per page
                </span>
              )}
            </div>

            {historyQuery.isLoading && !historyQuery.data && records.length === 0 ? (
              <div className="space-y-2" aria-hidden>
                {Array.from({ length: 3 }).map((_, index) => (
                  <Skeleton key={index} className="h-28 w-full rounded-panel" />
                ))}
              </div>
            ) : authError && records.length === 0 ? (
              <EmptyState
                icon={<History className="size-5" />}
                title="Sign in to view game history"
                description="Select a trader profile to load your per-profile game history, stats and replay records."
              />
            ) : historyQuery.isError && records.length === 0 ? (
              <ErrorState
                error={historyQuery.error}
                title="Could not load game history"
                onRetry={() => void historyQuery.refetch()}
              />
            ) : records.length === 0 ? (
              <EmptyState
                icon={<History className="size-5" />}
                title="No games played yet"
                description="Open a game case from the Games Arcade to create your first history record."
                action={
                  <Link
                    to="/games/cases"
                    className="inline-flex h-8 items-center rounded-[9px] bg-gradient-to-b from-[#7560ec] to-[#6f58e6] px-3 text-xs font-semibold text-white"
                  >
                    Browse game cases
                  </Link>
                }
              />
            ) : (
              <>
                {historyRefreshError != null && (
                  <InlineError
                    error={historyRefreshError}
                    onRetry={() => void historyQuery.refetch()}
                  />
                )}
                <div className="space-y-3">
                  {records.map((record) => (
                    <RecordSummary
                      key={record.id}
                      record={record}
                      lookup={lookup}
                      caseNames={caseNames}
                      onReplay={setReplayRecord}
                    />
                  ))}
                </div>
                {nextCursor && (
                  <div className="flex justify-center">
                    <Button
                      variant="secondary"
                      size="sm"
                      loading={historyQuery.isFetching}
                      onClick={loadMore}
                    >
                      Load more
                    </Button>
                  </div>
                )}
              </>
            )}
          </section>
        </div>

        <div className="min-w-0 space-y-4">
          <GameFeedPanel limit={50} />
        </div>
      </div>

      <Modal
        open={replayRecord != null}
        onClose={() => setReplayRecord(null)}
        title="Replay game record"
        description="Pure read-only replay from the stored compact audit tuple — no RNG or mutation."
        size="lg"
      >
        {replayRecord && <GameReplayPanel record={replayRecord} />}
      </Modal>
    </div>
  )
}
