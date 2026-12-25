import { useMemo, useState, type CSSProperties } from 'react'
import { useSearchParams } from 'react-router-dom'
import { GripVertical, Plus, RotateCcw, Star, X } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { GameCaseCard as GameCaseCardModel } from '../../api/games'
import {
  useGamePreferences,
  useGamesOverview,
  useToggleFavoriteGameCase,
} from '../../hooks/gamesQueries'
import {
  DEFAULT_GAME_FILTERS,
  gameFamilyLabel,
  gameFiltersToApiParams,
  gameFiltersToSearch,
  gamePoolLabel,
  gameRarityLabel,
  gameUnavailableReasonLabel,
  parseGameFilters,
  type GameFilters,
} from '../../lib/gameFilters'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SearchInput } from '../ui/SearchInput'
import { Skeleton } from '../ui/Skeleton'
import { InlineError, EmptyState } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { GameCaseCard } from './GameCaseCard'
import { GameCaseFilters } from './GameCaseFilters'

const MAX_FAVORITE_CASES = 50
const DEFAULT_MAX_CASES = 5

export interface BattleCasePickerProps {
  sequence: string[]
  onSequenceChange: (next: string[]) => void
  disabled?: boolean
  maxCases?: number
  className?: string
}

function caseFallbackName(card: GameCaseCardModel | undefined, caseId: string): string {
  return card?.name ?? caseId
}

/** Shared case browser for Case Battles: exact server filter/sort query keys,
 * rarity/family/pool badges and profile favorites merged client-side. Builds
 * the ordered 1..=5 case sequence (repetition allowed) with fee total. */
export function BattleCasePicker({
  sequence,
  onSequenceChange,
  disabled = false,
  maxCases = DEFAULT_MAX_CASES,
  className,
}: BattleCasePickerProps) {
  const [searchParams, setSearchParams] = useSearchParams()
  const [search, setSearch] = useState('')
  const filters = useMemo(() => parseGameFilters(searchParams), [searchParams])
  const apiParams = useMemo(() => gameFiltersToApiParams(filters), [filters])

  const filteredQuery = useGamesOverview(apiParams)
  const catalogQuery = useGamesOverview()
  const preferencesQuery = useGamePreferences()
  const toggleFavorite = useToggleFavoriteGameCase()
  const toast = useToast()

  const favoriteIds = useMemo(
    () => preferencesQuery.data?.favorite_case_ids ?? [],
    [preferencesQuery.data?.favorite_case_ids],
  )
  const favoriteSet = useMemo(() => new Set(favoriteIds), [favoriteIds])
  const catalogCards = useMemo(
    () => catalogQuery.data?.cases ?? [],
    [catalogQuery.data?.cases],
  )
  const cardsById = useMemo(() => {
    const map = new Map<string, GameCaseCardModel>()
    for (const card of catalogCards) {
      map.set(card.id, card)
    }
    for (const card of filteredQuery.data?.cases ?? []) {
      map.set(card.id, card)
    }
    return map
  }, [catalogCards, filteredQuery.data?.cases])

  const filteredCards = useMemo(() => {
    const cards = filteredQuery.data?.cases ?? []
    const scoped = filters.favorites
      ? cards.filter((card) => favoriteSet.has(card.id))
      : cards
    const needle = search.trim().toLowerCase()
    if (!needle) {
      return scoped
    }
    return scoped.filter(
      (card) =>
        card.name.toLowerCase().includes(needle) ||
        card.id.toLowerCase().includes(needle),
    )
  }, [favoriteSet, filteredQuery.data?.cases, filters.favorites, search])

  const pinnedCards = useMemo(
    () => catalogCards.filter((card) => favoriteSet.has(card.id)),
    [catalogCards, favoriteSet],
  )

  const seasonOptions = useMemo(() => {
    const season = catalogQuery.data?.current_season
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
  }, [catalogQuery.data?.current_season])

  const selectedCounts = useMemo(() => {
    const counts = new Map<string, number>()
    for (const caseId of sequence) {
      counts.set(caseId, (counts.get(caseId) ?? 0) + 1)
    }
    return counts
  }, [sequence])

  const feeTotalCents = useMemo(
    () =>
      sequence.reduce((sum, caseId) => sum + (cardsById.get(caseId)?.price_cents ?? 0), 0),
    [cardsById, sequence],
  )

  const atLimit = sequence.length >= maxCases

  const updateFilters = (next: GameFilters) => {
    setSearchParams(gameFiltersToSearch(next), { replace: true })
  }

  const addCase = (caseId: string) => {
    if (disabled || atLimit) {
      return
    }
    onSequenceChange([...sequence, caseId])
  }

  const removeAt = (index: number) => {
    if (disabled) {
      return
    }
    onSequenceChange(sequence.filter((_, position) => position !== index))
  }

  const moveCase = (index: number, direction: -1 | 1) => {
    const target = index + direction
    if (disabled || target < 0 || target >= sequence.length) {
      return
    }
    const next = [...sequence]
    const [moved] = next.splice(index, 1)
    next.splice(target, 0, moved)
    onSequenceChange(next)
  }

  const toggleFavoriteCase = (caseId: string) => {
    if (!preferencesQuery.data || toggleFavorite.isPending) {
      return
    }
    const favorite = !favoriteSet.has(caseId)
    if (favorite && favoriteIds.length >= MAX_FAVORITE_CASES) {
      toast.error('You can favorite at most 50 cases.', 'Favorites full')
      return
    }
    toggleFavorite.mutate(
      {
        caseId,
        favorite,
        currentFavoriteIds: favoriteIds,
      },
      {
        onError: (error) => toast.error(errorMessage(error), 'Favorite update failed'),
      },
    )
  }

  const addButton = (card: GameCaseCardModel, compact = false) => {
    const count = selectedCounts.get(card.id) ?? 0
    const blocked = disabled || atLimit || !card.available
    const lockLabel = gameUnavailableReasonLabel(card.unavailable_reason)
    return (
      <Button
        variant="secondary"
        size={compact ? 'xs' : 'sm'}
        fullWidth={!compact}
        className="games-cta-cool"
        disabled={blocked}
        aria-label={
          count > 0
            ? `Add to battle · in sequence ×${count}: ${card.name}`
            : `Add to battle: ${card.name}`
        }
        title={
          !card.available
            ? lockLabel || 'Case unavailable'
            : atLimit
              ? `Case sequence is limited to ${maxCases} entries`
              : undefined
        }
        leftIcon={<Plus className="size-3.5" aria-hidden />}
        onClick={() => addCase(card.id)}
      >
        {count > 0 ? `Add to battle · in sequence ×${count}` : 'Add to battle'}
      </Button>
    )
  }

  return (
    <section
      aria-label="Battle case picker"
      data-testid="battle-case-picker"
      className={cn('min-w-0 space-y-3', className)}
    >
      <header>
        <h2 className="font-display text-sm font-semibold text-text">Build the battle</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Pick an ordered sequence of 1 to {maxCases} cases (repetition allowed). Every seat
          opens every case once in order and pays the same summed entry fee.
        </p>
      </header>

      <section
        aria-label="Selected case sequence"
        data-testid="battle-case-sequence-panel"
        className="games-panel games-lineup-panel min-w-0 space-y-2.5 p-3"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-xs font-semibold text-text">
            Case sequence · {sequence.length} / {maxCases}
          </h3>
          <div className="flex items-center gap-2 text-[11px] text-text3">
            <span>Entry fee per seat</span>
            <span
              data-testid="battle-fee-total"
              className="num games-count-badge inline-flex items-center rounded-full border px-2 py-0.5 font-semibold"
            >
              {formatUsd(feeTotalCents)}
            </span>
          </div>
        </div>
        {sequence.length === 0 ? (
          <p
            role="status"
            data-testid="battle-sequence-empty"
            className="games-stat-tile text-center text-[11px] text-text3"
          >
            No cases selected yet. Add 1 to {maxCases} cases from the shared case browser
            below.
          </p>
        ) : (
          <ol data-testid="battle-case-sequence" className="games-lineup">
            {sequence.map((caseId, index) => {
              const card = cardsById.get(caseId)
              const name = caseFallbackName(card, caseId)
              return (
                <li
                  key={`${caseId}:${index}`}
                  data-testid="battle-sequence-item"
                  data-order={index + 1}
                  data-case-id={caseId}
                  style={
                    {
                      '--games-accent': card?.theme.accent || 'var(--color-game-violet)',
                    } as CSSProperties
                  }
                  className="games-lineup-item"
                >
                  <span className="games-lineup-slot flex items-center gap-1.5 text-[11px] font-semibold">
                    <GripVertical className="size-3.5 text-text3" aria-hidden />
                    <span className="num">#{index + 1}</span>
                  </span>
                  <span className="games-lineup-thumb size-7 shrink-0 rounded-md" aria-hidden />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-xs font-semibold text-text" title={name}>
                      {name}
                    </span>
                    <span className="num block text-[10px] text-text3">
                      {caseId}
                      {card ? ` · ${formatUsd(card.price_cents)}` : ''}
                    </span>
                  </span>
                  <span className="games-lineup-controls flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      aria-label={`Move ${name} earlier`}
                      disabled={disabled || index === 0}
                      onClick={() => moveCase(index, -1)}
                      className="flex size-7 items-center justify-center rounded-md border text-[11px] transition-colors disabled:opacity-35"
                    >
                      ↑
                    </button>
                    <button
                      type="button"
                      aria-label={`Move ${name} later`}
                      disabled={disabled || index === sequence.length - 1}
                      onClick={() => moveCase(index, 1)}
                      className="flex size-7 items-center justify-center rounded-md border text-[11px] transition-colors disabled:opacity-35"
                    >
                      ↓
                    </button>
                    <button
                      type="button"
                      aria-label={`Remove ${name} from battle`}
                      disabled={disabled}
                      onClick={() => removeAt(index)}
                      className="games-lineup-remove flex size-7 items-center justify-center rounded-md border transition-colors disabled:opacity-35"
                    >
                      <X className="size-3.5" aria-hidden />
                    </button>
                  </span>
                </li>
              )
            })}
          </ol>
        )}
        {atLimit && (
          <p role="status" className="text-[10px] text-warn">
            Case sequence is at the {maxCases}-case limit. Remove a case to change the order.
          </p>
        )}
      </section>

      {pinnedCards.length > 0 && (
        <section
          aria-label="Pinned favorite cases"
          data-testid="battle-pinned-favorites"
          className="games-pinned-panel space-y-2 p-2.5"
        >
          <h3 className="flex items-center gap-1.5 text-[11px] font-semibold text-warn">
            <Star className="size-3.5" fill="currentColor" aria-hidden /> Pinned favorites
          </h3>
          <ul className="grid min-w-0 grid-cols-1 gap-1.5 sm:grid-cols-2">
            {pinnedCards.map((card) => (
              <li
                key={card.id}
                data-testid="battle-pinned-case"
                data-case-id={card.id}
                className="games-pinned-row flex min-w-0 flex-wrap items-center gap-2 px-2.5 py-1.5"
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs font-semibold text-text" title={card.name}>
                    {card.name}
                  </span>
                  <span className="mt-0.5 flex flex-wrap items-center gap-1">
                    <Badge tone="info" data-tone="info" className="games-chip">
                      {gameRarityLabel(card.rarity)}
                    </Badge>
                    <Badge tone="outline" data-tone="outline" className="games-chip">
                      {gameFamilyLabel(card.family)}
                    </Badge>
                    <Badge tone="neutral" data-tone="outline" className="games-chip">
                      {gamePoolLabel(card.pool_type)}
                    </Badge>
                    <span className="num text-[10px] text-text3">
                      {formatUsd(card.price_cents)}
                    </span>
                  </span>
                </span>
                {addButton(card, true)}
              </li>
            ))}
          </ul>
        </section>
      )}

      <div className="games-filter-shell min-w-0 space-y-2.5 p-3">
        <div className="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchInput
            value={search}
            onChange={setSearch}
            aria-label="Search cases"
            placeholder="Filter loaded cases by name or id…"
            inputSize="sm"
          />
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<RotateCcw className="size-3.5" aria-hidden />}
            onClick={() => {
              setSearch('')
              setSearchParams(gameFiltersToSearch(DEFAULT_GAME_FILTERS), { replace: true })
            }}
          >
            Clear filters
          </Button>
        </div>

        <GameCaseFilters
          value={filters}
          onChange={updateFilters}
          seasonOptions={seasonOptions}
        />

        {filteredQuery.isLoading && !filteredQuery.data ? (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2" aria-hidden>
            {Array.from({ length: 4 }).map((_, index) => (
              <Skeleton key={index} className="h-56 w-full rounded-panel" />
            ))}
          </div>
        ) : filteredQuery.isError && !filteredQuery.data ? (
          <InlineError
            error={filteredQuery.error}
            onRetry={() => void filteredQuery.refetch()}
          />
        ) : filteredCards.length === 0 ? (
          <EmptyState
            title="No game cases match these filters"
            description="Try clearing a filter or changing the sort/order."
            action={
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setSearch('')
                  setSearchParams(gameFiltersToSearch(DEFAULT_GAME_FILTERS), {
                    replace: true,
                  })
                }}
              >
                Clear filters
              </Button>
            }
          />
        ) : (
          <>
            {filteredQuery.isError && (
              <InlineError
                error={filteredQuery.error}
                onRetry={() => void filteredQuery.refetch()}
              />
            )}
            <div
              data-testid="battle-case-grid"
              className={
                filters.view === 'list'
                  ? 'grid grid-cols-1 gap-3'
                  : 'grid grid-cols-1 gap-3 sm:grid-cols-2'
              }
            >
              {filteredCards.map((card) => (
                <div
                  key={card.id}
                  data-testid="battle-case-option"
                  data-case-id={card.id}
                  className="games-case-option min-w-0"
                >
                  <GameCaseCard
                    card={card}
                    favorite={favoriteSet.has(card.id)}
                    favoritePending={toggleFavorite.isPending}
                    onToggleFavorite={
                      preferencesQuery.data
                        ? () => toggleFavoriteCase(card.id)
                        : undefined
                    }
                    layout={filters.view}
                  />
                  {addButton(card)}
                </div>
              ))}
            </div>
          </>
        )}
      </div>
    </section>
  )
}
