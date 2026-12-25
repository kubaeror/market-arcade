import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowLeft, Award, Gamepad2, ListChecks, Sparkles, Trophy } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  ClaimGameProgressionRequest,
  GameProgressionView,
  ProgressionClaimTarget,
} from '../../api/games'
import {
  useClaimGameProgression,
  useGameProgression,
} from '../../hooks/gamesQueries'
import {
  isAmbiguousGameMutationError,
  pendingRequestAfterError,
  resolveGameRequest,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { formatQty } from '../../lib/format'
import { PageShell } from '../../components/layout/PageShell'
import { GameAchievementsPanel } from '../../components/games/GameAchievementsPanel'
import { GameMissionsPanel } from '../../components/games/GameMissionsPanel'
import { GamePassPanel } from '../../components/games/GamePassPanel'
import { Button } from '../../components/ui/Button'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'

function targetKey(target: ProgressionClaimTarget): string {
  return target.kind === 'pass_tier'
    ? `tier:${target.tier}`
    : `mission:${target.mission_id}`
}

/** Arcade Pass progression: season XP/tier track, season missions with claim
 * buttons, lifetime achievements and earned game-owned titles/badges. */
export function GamesProgressionPage() {
  const progressionQuery = useGameProgression()
  const claimProgression = useClaimGameProgression()

  const [pending, setPending] =
    useState<PendingGameRequest<ClaimGameProgressionRequest> | null>(null)
  const [submittingKey, setSubmittingKey] = useState<string | null>(null)
  const [lastTarget, setLastTarget] = useState<ProgressionClaimTarget | null>(null)
  const [claimError, setClaimError] = useState<unknown>(null)

  const view: GameProgressionView | undefined = progressionQuery.data

  const runClaim = async (target: ProgressionClaimTarget) => {
    if (!view || submittingKey != null) {
      return
    }
    const body: ClaimGameProgressionRequest = {
      season_index: view.season.season_index,
      target,
    }
    const request = resolveGameRequest(pending, body)
    setPending(request)
    setLastTarget(target)
    setClaimError(null)
    setSubmittingKey(targetKey(target))
    try {
      await claimProgression.mutateAsync({
        body: request.body,
        idempotencyKey: request.key,
      })
      setPending(null)
      setLastTarget(null)
    } catch (error) {
      setClaimError(error)
      setPending(pendingRequestAfterError(request, error))
      if (isApiError(error) && error.code === 'stale_season_claim') {
        // The view holds an expired season index; refresh it before any
        // retry so the next claim uses the current season_index.
        await progressionQuery.refetch()
      }
    } finally {
      setSubmittingKey(null)
    }
  }

  const submittingTier =
    submittingKey?.startsWith('tier:') === true
      ? Number(submittingKey.slice('tier:'.length))
      : null
  const submittingMissionId =
    submittingKey?.startsWith('mission:') === true
      ? submittingKey.slice('mission:'.length)
      : null
  const claimCode = isApiError(claimError) ? claimError.code : null
  const canRetryClaim =
    claimError != null &&
    isAmbiguousGameMutationError(claimError) &&
    lastTarget != null

  return (
    <PageShell width="wide" data-testid="games-progression-page" className="min-w-0">
      <nav aria-label="Breadcrumb" className="text-[11px] text-text3">
        <Link
          to="/games"
          className="inline-flex items-center gap-1 text-text2 hover:text-lavender"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Games
        </Link>
      </nav>

      <header className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0 max-w-3xl">
          <p className="micro-label flex items-center gap-1.5 text-lavender-dim">
            <Gamepad2 className="size-3.5" aria-hidden /> VAULT730 Arcade
          </p>
          <h1 className="mt-1 font-display text-2xl font-extrabold tracking-tight text-white lg:text-[28px]">
            Arcade Pass &amp; Progression
          </h1>
          <p className="mt-1 text-xs leading-relaxed text-text2">
            Season XP, ten pass tiers, five season missions and twelve lifetime achievements with
            game-owned cosmetic titles and badges. Progression is read-only until you claim
            rewards.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Link
            to="/games/cases"
            title="Favorite cases on the cases list; full game preferences are on any case detail page."
            className="inline-flex h-8 items-center rounded-card border border-line bg-raised px-3 text-xs font-medium text-text2 hover:text-text"
          >
            <Sparkles className="mr-1.5 size-3.5" aria-hidden /> Preferences &amp; favorites
            in game cases
          </Link>
          <Link
            to="/games/leaderboards"
            className="inline-flex h-8 items-center rounded-card border border-line bg-raised px-3 text-xs font-medium text-text2 hover:text-text"
          >
            <Trophy className="mr-1.5 size-3.5" aria-hidden /> Leaderboards
          </Link>
          <Link
            to="/games/history"
            className="inline-flex h-8 items-center rounded-card border border-line bg-raised px-3 text-xs font-medium text-text2 hover:text-text"
          >
            History &amp; stats
          </Link>
        </div>
      </header>

      {claimError != null && (
        <div
          role="alert"
          data-testid="progression-claim-error"
          className="flex flex-wrap items-start justify-between gap-2 rounded-panel border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
        >
          <div className="min-w-0 space-y-0.5">
            <p>{errorMessage(claimError)}</p>
            {claimCode && (
              <p className="num text-[10px] font-semibold">{claimCode}</p>
            )}
            {canRetryClaim && (
              <p className="text-[10px] text-text3">
                Retrying reuses the same idempotency key so the claim cannot apply twice.
              </p>
            )}
          </div>
          {canRetryClaim && lastTarget && (
            <Button
              variant="secondary"
              size="xs"
              onClick={() => void runClaim(lastTarget)}
            >
              Retry claim
            </Button>
          )}
        </div>
      )}

      {progressionQuery.isLoading && !view ? (
        <div className="space-y-3" role="status" aria-live="polite">
          <p className="text-xs text-text3">Loading progression…</p>
          <div className="panel-surface space-y-3 p-5">
            <Skeleton className="h-6 w-48" />
            <Skeleton className="h-3 w-72 max-w-full" />
            <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-5">
              {Array.from({ length: 5 }, (_, index) => (
                <Skeleton key={index} className="h-24 w-full rounded-card" />
              ))}
            </div>
          </div>
          <div className="grid gap-3 lg:grid-cols-2">
            <Skeleton className="h-64 w-full rounded-panel" />
            <Skeleton className="h-64 w-full rounded-panel" />
          </div>
        </div>
      ) : progressionQuery.isError && !view ? (
        <ErrorState
          error={progressionQuery.error}
          title="Could not load game progression"
          onRetry={() => void progressionQuery.refetch()}
        />
      ) : view ? (
        <>
          <GamePassPanel
            view={view}
            worldTimeMs={progressionQuery.data?.world_time_ms}
            onClaimTier={(tier) => void runClaim({ kind: 'pass_tier', tier })}
            pendingTier={submittingTier}
            disabled={submittingKey != null}
          />
          <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,0.9fr)_minmax(0,1.1fr)]">
            <div className="min-w-0 space-y-4">
              <GameMissionsPanel
                view={view}
                onClaimMission={(missionId) =>
                  void runClaim({ kind: 'mission', mission_id: missionId })
                }
                pendingMissionId={submittingMissionId}
                disabled={submittingKey != null}
              />
              <section
                aria-label="Progression notes"
                className="rounded-panel border border-line bg-surface p-4 text-[11px] leading-relaxed text-text3 shadow-card"
              >
                <h2 className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
                  <Award className="size-4 text-lavender" aria-hidden /> How progression works
                </h2>
                <ul className="mt-2 list-disc space-y-1 pl-4">
                  <li>
                    Open cases and win Upgrader or Case Battles to earn season XP. Bulk case
                    opens count per case.
                  </li>
                  <li>
                    Unlocked tiers and completed missions forfeit at season rollover if left
                    unclaimed; the countdown above shows the remaining world time.
                  </li>
                  <li>
                    Claims only grant game-owned cosmetic titles and badges; consecutive clicks
                    reuse the same idempotency key until a claim is confirmed.
                  </li>
                </ul>
              </section>
            </div>
            <div className="min-w-0 space-y-4">
              <GameAchievementsPanel view={view} />
              <section
                aria-label="Mission counters"
                className="rounded-panel border border-line bg-surface p-4 shadow-card"
              >
                <h2 className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
                  <ListChecks className="size-4 text-lavender" aria-hidden /> Season at a glance
                </h2>
                <p className="mt-1 text-[11px] text-text3">
                  {view.season.name} · Season #{view.season.season_number + 1} · current tier{' '}
                  {view.current_tier} of {view.tiers.length}
                </p>
                <p className="num mt-2 text-xs text-text2">
                  {formatQty(view.xp)} XP earned this season · {formatQty(view.titles.length)}{' '}
                  cosmetic titles earned
                </p>
              </section>
            </div>
          </div>
        </>
      ) : (
        <ErrorState
          error={new Error('No progression data available')}
          title="No progression data"
          onRetry={() => void progressionQuery.refetch()}
        />
      )}
    </PageShell>
  )
}
