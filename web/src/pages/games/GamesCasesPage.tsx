import { useMemo } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { Gamepad2, RotateCcw, SearchX } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { useGamePreferences, useGamesOverview, useToggleFavoriteGameCase } from '../../hooks/gamesQueries'
import {
  DEFAULT_GAME_FILTERS,
  gameFiltersToApiParams,
  gameFiltersToSearch,
  parseGameFilters,
} from '../../lib/gameFilters'
import { formatQty } from '../../lib/format'
import { PageShell } from '../../components/layout/PageShell'
import { GameCaseCard, GameCaseSpotlight } from '../../components/games/GameCaseCard'
import { GameCaseFilters } from '../../components/games/GameCaseFilters'
import { Button } from '../../components/ui/Button'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'

/** Public game cases browser backed by strict server filters/sort; favorites
 * merge client-side from preferences and never enter cached public payloads. */
export function GamesCasesPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const filters = useMemo(() => parseGameFilters(searchParams), [searchParams])
  const apiParams = useMemo(() => gameFiltersToApiParams(filters), [filters])
  const overviewQuery = useGamesOverview(apiParams)
  const preferencesQuery = useGamePreferences(true)
  const toggleFavorite = useToggleFavoriteGameCase()
  const toast = useToast()

  const overview = overviewQuery.data
  const cards = useMemo(() => overview?.cases ?? [], [overview?.cases])
  const favorites = useMemo(
    () => new Set(preferencesQuery.data?.favorite_case_ids ?? []),
    [preferencesQuery.data?.favorite_case_ids],
  )
  const visibleCards = useMemo(
    () => (filters.favorites ? cards.filter((card) => favorites.has(card.id)) : cards),
    [cards, favorites, filters.favorites],
  )
  const totalCases = overview?.case_count ?? cards.length
  const caseOfDay =
    overview?.case_of_day != null
      ? (overview.cases.find((card) => card.id === overview.case_of_day) ?? null)
      : null

  const updateFilters = (next: typeof filters) => {
    setSearchParams(gameFiltersToSearch(next), { replace: true })
  }

  const seasonOptions = useMemo(() => {
    const season = overview?.current_season
    if (!season) {
      return []
    }
    const options = [{ value: season.id, label: season.name }]
    if (season.next_season_id && season.next_season_id !== season.id) {
      options.push({
        value: season.next_season_id,
        label: season.next_season_id.replace(/^./, (char) => char.toUpperCase()),
      })
    }
    return options
  }, [overview?.current_season])

  const clearFilters = () => {
    setSearchParams(gameFiltersToSearch(DEFAULT_GAME_FILTERS), { replace: true })
  }

  const favoriteIds = useMemo(
    () => preferencesQuery.data?.favorite_case_ids ?? [],
    [preferencesQuery.data?.favorite_case_ids],
  )

  const toggleFavoriteCase = (caseId: string, currentlyFavorite: boolean) => {
    if (toggleFavorite.isPending) {
      return
    }
    if (!currentlyFavorite && favoriteIds.length >= 50) {
      toast.error('You can favorite at most 50 cases.', 'Favorites full')
      return
    }
    toggleFavorite.mutate(
      {
        caseId,
        favorite: !currentlyFavorite,
        currentFavoriteIds: favoriteIds,
      },
      {
        onError: (error) => toast.error(errorMessage(error), 'Favorite update failed'),
      },
    )
  }

  return (
    <PageShell width="wide" className="games-theme">
      <header className="games-hero min-w-0 p-4 sm:p-5 lg:p-6">
        <div className="relative flex flex-wrap items-end justify-between gap-4">
          <div>
            <p className="micro-label flex items-center gap-1.5">
              <Gamepad2 className="size-3.5 text-game-cyan" aria-hidden />
              <span className="bg-gradient-to-r from-game-cyan via-game-violet to-game-magenta bg-clip-text text-transparent">
                Games Arcade
              </span>
            </p>
            <h1 className="games-title mt-1.5 text-2xl sm:text-3xl">Game cases</h1>
            <p className="mt-2 max-w-2xl text-xs leading-relaxed text-text2">
              Browse every game case with explicit odds, reference and live EV/RTP, and
              season/event availability. Prices, odds and Case of the Day never change per profile.
            </p>
          </div>
          <Link
            to="/games"
            className="inline-flex h-8 items-center rounded-full border border-game-line bg-game-panel/70 px-3 text-xs font-semibold text-game-cyan transition-colors hover:border-game-line-strong hover:bg-game-panel-2 hover:text-white"
          >
            Back to Games hub
          </Link>
        </div>
      </header>

      {overviewQuery.isLoading && !overview ? (
        <div className="games-panel min-w-0 p-3">
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4">
            {Array.from({ length: 12 }).map((_, index) => (
              <SkeletonCard key={index} />
            ))}
          </div>
        </div>
      ) : overviewQuery.isError && !overview ? (
        <ErrorState
          className="games-panel"
          error={overviewQuery.error}
          title="Could not load game cases"
          onRetry={() => void overviewQuery.refetch()}
        />
      ) : overview && !overview.available ? (
        <EmptyState
          className="games-panel"
          icon={<Gamepad2 className="size-5" />}
          title="Games are unavailable"
          description="The game cases artifact is not loaded on this world server. Existing history, stats and preferences remain readable, but cases cannot be opened until the artifact is present."
          action={
            <Link
              to="/games"
              className="inline-flex h-8 items-center rounded-full border border-game-line bg-game-panel-2 px-3 text-xs font-semibold text-game-cyan hover:border-game-line-strong hover:text-white"
            >
              Back to Games hub
            </Link>
          }
        />
      ) : (
        <>
          {caseOfDay && !filters.favorites && <GameCaseSpotlight card={caseOfDay} />}

          <GameCaseFilters
            value={filters}
            onChange={updateFilters}
            seasonOptions={seasonOptions}
          />

          {overviewQuery.isError && overview && (
            <ErrorState
              className="games-panel"
              error={overviewQuery.error}
              title="Refresh failed — showing cached cases"
              onRetry={() => void overviewQuery.refetch()}
              compact
            />
          )}

          {visibleCards.length === 0 ? (
            <EmptyState
              className="games-panel"
              icon={<SearchX className="size-5" />}
              title={
                filters.favorites
                  ? 'No favorite cases match this view'
                  : 'No game cases match these filters'
              }
              description={
                filters.favorites
                  ? 'Mark cases as favorites or disable the favorites-only filter to see the full catalog.'
                  : 'Try clearing a filter or changing the sort/order.'
              }
              action={
                <Button
                  variant="secondary"
                  size="sm"
                  className="games-secondary"
                  onClick={clearFilters}
                  leftIcon={<RotateCcw className="size-3.5" />}
                >
                  Clear filters
                </Button>
              }
            />
          ) : (
            <>
              <p className="num text-[11px] tracking-[0.08em] text-game-cyan/75 uppercase">
                Showing {formatQty(visibleCards.length)} of {formatQty(totalCases)} cases
              </p>
              <div
                className={
                  filters.view === 'list'
                    ? 'grid grid-cols-1 gap-3'
                    : 'grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4'
                }
                data-testid="game-cases-grid"
                data-view={filters.view}
              >
                {visibleCards.map((card) => (
                  <GameCaseCard
                    key={card.id}
                    card={card}
                    favorite={favorites.has(card.id)}
                    favoritePending={toggleFavorite.isPending}
                    onToggleFavorite={
                      preferencesQuery.data
                        ? () => toggleFavoriteCase(card.id, favorites.has(card.id))
                        : undefined
                    }
                    layout={filters.view}
                  />
                ))}
              </div>
            </>
          )}
        </>
      )}
    </PageShell>
  )
}

export { GameCaseDetailPage } from './GameCaseDetailPage'
