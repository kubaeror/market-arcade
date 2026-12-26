import { useId, useState } from 'react'

import { errorMessage } from '../../api/client'
import type { GamePreferencesPatch, GamesPreferences } from '../../api/games'
import {
  useGamePreferences,
  useUpdateGamePreferences,
} from '../../hooks/gamesQueries'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { centsToInput, parseUsdToCents } from '../../lib/format'
import {
  pendingRequestAfterError,
  resolveGameRequest,
  shouldRetryWithSameKey,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { Button } from '../ui/Button'
import { Select } from '../ui/Select'

const MAX_FAVORITES = 50
const MAX_THRESHOLD_CENTS = 1_000_000_000

interface PreferencesDraft {
  caseIds: string
  targetSkus: string
  instantResolve: boolean
  defaultBattleMode: 'highest' | 'underdog'
  thresholdInput: string
}

function parseList(raw: string): string[] {
  const seen = new Set<string>()
  const values: string[] = []
  for (const part of raw.split(/[,\n]/)) {
    const value = part.trim()
    if (!value || seen.has(value)) {
      continue
    }
    seen.add(value)
    values.push(value)
  }
  return values
}

function draftFromPreferences(preferences: GamesPreferences): PreferencesDraft {
  return {
    caseIds: preferences.favorite_case_ids.join(', '),
    targetSkus: preferences.favorite_target_skus.join(', '),
    instantResolve: preferences.instant_resolve,
    defaultBattleMode: preferences.default_battle_mode,
    thresholdInput: centsToInput(preferences.auto_sell_threshold_cents),
  }
}

/** Stable signature of saved preference fields only — excludes envelope
 * revision/world_time_ms so live SSE/poll refetches never wipe a dirty draft. */
function preferencesSignature(preferences: GamesPreferences): string {
  return JSON.stringify({
    favorite_case_ids: preferences.favorite_case_ids,
    favorite_target_skus: preferences.favorite_target_skus,
    instant_resolve: preferences.instant_resolve,
    default_battle_mode: preferences.default_battle_mode,
    auto_sell_threshold_cents: preferences.auto_sell_threshold_cents,
  })
}

interface BuildPatchResult {
  patch: GamePreferencesPatch
  errors: string[]
}

function buildPatch(draft: PreferencesDraft, loaded: GamesPreferences): BuildPatchResult {
  const errors: string[] = []
  const patch: GamePreferencesPatch = {}
  const caseIds = parseList(draft.caseIds)
  const targetSkus = parseList(draft.targetSkus)
  if (caseIds.length > MAX_FAVORITES) {
    errors.push(`Maximum ${MAX_FAVORITES} favorite cases allowed.`)
  }
  if (targetSkus.length > MAX_FAVORITES) {
    errors.push(`Maximum ${MAX_FAVORITES} favorite target SKUs allowed.`)
  }
  if (JSON.stringify(caseIds) !== JSON.stringify(loaded.favorite_case_ids)) {
    patch.favorite_case_ids = caseIds
  }
  if (JSON.stringify(targetSkus) !== JSON.stringify(loaded.favorite_target_skus)) {
    patch.favorite_target_skus = targetSkus
  }
  if (draft.instantResolve !== loaded.instant_resolve) {
    patch.instant_resolve = draft.instantResolve
  }
  if (draft.defaultBattleMode !== loaded.default_battle_mode) {
    patch.default_battle_mode = draft.defaultBattleMode
  }
  const thresholdRaw = draft.thresholdInput.trim()
  if (thresholdRaw === '') {
    if (loaded.auto_sell_threshold_cents !== null) {
      patch.auto_sell_threshold_cents = null
    }
  } else {
    const cents = parseUsdToCents(thresholdRaw)
    if (cents == null || cents > MAX_THRESHOLD_CENTS) {
      errors.push('Enter a valid dollar threshold between $0.01 and $10,000,000.00.')
    } else if (cents !== loaded.auto_sell_threshold_cents) {
      patch.auto_sell_threshold_cents = cents
    }
  }
  return { patch, errors }
}

/** Profile game preferences editor: favorites (capped at 50), instant resolve,
 * default battle mode and nullable auto-sell threshold (absent vs explicit null). */
export function GamePreferencesPanel({ className }: { className?: string }) {
  const preferencesQuery = useGamePreferences(true)
  const updatePreferences = useUpdateGamePreferences()
  const caseIdsId = useId()
  const targetIdsId = useId()
  const modeId = useId()
  const thresholdId = useId()
  const thresholdHintId = useId()

  const [draft, setDraft] = useState<PreferencesDraft | null>(null)
  const [pending, setPending] = useState<PendingGameRequest<GamePreferencesPatch> | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [formError, setFormError] = useState<string | null>(null)
  const [requestError, setRequestError] = useState<unknown>(null)

  const loaded = preferencesQuery.data ?? null
  const signature = loaded ? preferencesSignature(loaded) : ''
  useResetOnChange(signature, () => {
    if (loaded) {
      setDraft(draftFromPreferences(loaded))
      setPending(null)
      setRequestError(null)
      setFormError(null)
    }
  })

  if (preferencesQuery.isLoading && !loaded) {
    return (
      <section
        aria-label="Game preferences"
        className={`games-panel rounded-panel border border-line bg-surface p-4 shadow-card ${className ?? ''}`}
      >
        <h2 className="font-display text-sm font-semibold text-text">Game preferences</h2>
        <p className="mt-2 text-xs text-text3">Loading preferences…</p>
      </section>
    )
  }

  if (preferencesQuery.isError && !loaded) {
    return (
      <section
        aria-label="Game preferences"
        className={`games-panel rounded-panel border border-line bg-surface p-4 shadow-card ${className ?? ''}`}
      >
        <h2 className="font-display text-sm font-semibold text-text">Game preferences</h2>
        <div role="alert" className="mt-2 space-y-2 rounded-card border border-loss/30 bg-loss/8 p-3 text-xs text-loss">
          <p>{errorMessage(preferencesQuery.error)}</p>
          <Button variant="secondary" size="xs" onClick={() => void preferencesQuery.refetch()}>
            Try again
          </Button>
        </div>
      </section>
    )
  }

  if (!loaded || !draft) {
    return null
  }

  const save = async () => {
    if (submitting) {
      return
    }
    const { patch, errors } = buildPatch(draft, loaded)
    setFormError(errors.length > 0 ? errors.join(' ') : null)
    if (errors.length > 0) {
      return
    }
    if (Object.keys(patch).length === 0) {
      setFormError('No preference changes to save.')
      return
    }
    const request = resolveGameRequest(pending, patch)
    setPending(request)
    setRequestError(null)
    setSubmitting(true)
    try {
      await updatePreferences.mutateAsync({
        body: request.body,
        idempotencyKey: request.key,
      })
      setPending(null)
    } catch (error) {
      setRequestError(error)
      if (shouldRetryWithSameKey(error)) {
        setPending(pendingRequestAfterError(request, error))
      } else {
        setPending(null)
        setDraft(draftFromPreferences(loaded))
      }
    } finally {
      setSubmitting(false)
    }
  }

  const caseCount = parseList(draft.caseIds).length
  const targetCount = parseList(draft.targetSkus).length

  return (
    <section
      aria-label="Game preferences"
      data-testid="game-preferences-panel"
      className={`games-panel min-w-0 space-y-4 rounded-panel border border-line bg-surface p-4 shadow-card ${className ?? ''}`}
    >
      <div>
        <h2 className="font-display text-sm font-semibold text-text">Game preferences</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Saved per profile with idempotent updates. Filters and views stay in the URL only.
        </p>
      </div>

      <div className="grid gap-3 md:grid-cols-2">
        <div className="space-y-1">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor={caseIdsId}
              className="text-[11px] font-semibold text-text2"
            >
              Favorite case IDs
            </label>
            <span className="num text-[10px] text-text3">
              {caseCount} / {MAX_FAVORITES}
            </span>
          </div>
          <textarea
            id={caseIdsId}
            value={draft.caseIds}
            onChange={(event) => setDraft({ ...draft, caseIds: event.target.value })}
            rows={2}
            placeholder="gcase_0001, gcase_0002"
            className="w-full rounded-control border border-line bg-bg/70 px-2.5 py-2 text-xs text-text outline-none focus:border-purple/60"
          />
        </div>
        <div className="space-y-1">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor={targetIdsId}
              className="text-[11px] font-semibold text-text2"
            >
              Favorite target SKUs
            </label>
            <span className="num text-[10px] text-text3">
              {targetCount} / {MAX_FAVORITES}
            </span>
          </div>
          <textarea
            id={targetIdsId}
            value={draft.targetSkus}
            onChange={(event) => setDraft({ ...draft, targetSkus: event.target.value })}
            rows={2}
            placeholder="skin-ak47-redline_ft_normal"
            className="w-full rounded-control border border-line bg-bg/70 px-2.5 py-2 text-xs text-text outline-none focus:border-purple/60"
          />
        </div>
      </div>

      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <label className="flex cursor-pointer items-center gap-2 self-end rounded-control border border-line bg-bg/40 px-3 py-2 text-xs text-text2">
          <input
            type="checkbox"
            checked={draft.instantResolve}
            onChange={(event) => setDraft({ ...draft, instantResolve: event.target.checked })}
            className="size-4 accent-lavender"
          />
          Instant resolve
        </label>
        <div className="space-y-1">
          <label htmlFor={modeId} className="text-[11px] font-semibold text-text2">
            Default battle mode
          </label>
          <Select
            id={modeId}
            size="sm"
            value={draft.defaultBattleMode}
            onChange={(next) =>
              setDraft({ ...draft, defaultBattleMode: next as 'highest' | 'underdog' })
            }
            options={[
              { value: 'highest', label: 'Highest' },
              { value: 'underdog', label: 'Underdog' },
            ]}
          />
        </div>
        <div className="space-y-1">
          <label htmlFor={thresholdId} className="text-[11px] font-semibold text-text2">
            Auto-sell threshold ($)
          </label>
          <input
            id={thresholdId}
            type="text"
            inputMode="decimal"
            aria-describedby={thresholdHintId}
            value={draft.thresholdInput}
            onChange={(event) => setDraft({ ...draft, thresholdInput: event.target.value })}
            placeholder="Leave empty to clear"
            className="h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-purple/60"
          />
          <p
            id={thresholdHintId}
            data-testid="auto-sell-opt-in-copy"
            className="text-[10px] leading-snug text-text3"
          >
            Opt-in: when set, eligible groups under this threshold are sold to VAULT
            automatically after future results. Leave empty to turn off (default off).
          </p>
        </div>
      </div>

      {formError && (
        <p
          role="alert"
          className="rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-xs text-warn"
        >
          {formError}
        </p>
      )}
      {requestError != null && (
        <div
          role="alert"
          className="space-y-1 rounded-card border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
        >
          <p>{errorMessage(requestError)}</p>
          {shouldRetryWithSameKey(requestError) && pending != null && (
            <p className="text-[10px] text-text3">
              Retrying will reuse the same idempotency key.
            </p>
          )}
        </div>
      )}

      <div className="flex items-center justify-end gap-2">
        <Button
          variant="primary"
          size="sm"
          className="games-cta-cool"
          loading={submitting || updatePreferences.isPending}
          onClick={() => void save()}
        >
          Save preferences
        </Button>
      </div>
    </section>
  )
}
