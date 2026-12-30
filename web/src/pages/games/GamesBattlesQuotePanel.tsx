import type { CSSProperties } from 'react'
import { ShieldCheck } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { BattleMode } from '../../api/games'
import { formatUsd, humanizeKey } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Skeleton } from '../../components/ui/Skeleton'
import { InlineError } from '../../components/ui/States'
import { MAX_CASES, type useGamesBattlesPage } from './useGamesBattlesPage'

type PageState = ReturnType<typeof useGamesBattlesPage>

function modeLabel(mode: BattleMode): string {
  return mode === 'highest' ? 'Highest' : 'Underdog'
}

export function GamesBattlesQuotePanel({
  request,
  quoteQuery,
  quote,
  mode,
  executeError,
  executeApiError,
  requestedBots,
  availableBots,
  requiredCents,
  availableCents,
  retryExecute,
  submitting,
  handleExecute,
}: {
  request: PageState['request']
  quoteQuery: PageState['quoteQuery']
  quote: PageState['quote']
  mode: PageState['mode']
  executeError: PageState['executeError']
  executeApiError: PageState['executeApiError']
  requestedBots: PageState['requestedBots']
  availableBots: PageState['availableBots']
  requiredCents: PageState['requiredCents']
  availableCents: PageState['availableCents']
  retryExecute: PageState['retryExecute']
  submitting: boolean
  handleExecute: PageState['handleExecute']
}) {
  return (
    <section
      aria-label="Case Battle quote"
      data-testid="battle-quote-panel"
      aria-busy={quoteQuery.isFetching || submitting || undefined}
      className="games-panel games-panel-glow games-ticket min-w-0 space-y-3 p-4"
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
            <ShieldCheck className="size-4 text-lavender" aria-hidden /> Battle quote
          </h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Read-only server quote is non-binding — eligible bots and roster may change
            at execute; capital status is only a snapshot.
          </p>
        </div>
        <Badge tone="lavender" data-tone="lavender" className="games-chip">
          {modeLabel(mode)}
        </Badge>
      </header>

      {!request ? (
        <p
          role="status"
          data-testid="battle-quote-empty"
          className="games-stat-tile text-center text-xs text-text3"
        >
          Select 1 to {MAX_CASES} cases to request a battle quote.
        </p>
      ) : quoteQuery.isLoading && !quote ? (
        <div className="space-y-2" aria-hidden>
          <Skeleton className="h-16 w-full rounded-card" />
          <Skeleton className="h-24 w-full rounded-card" />
        </div>
      ) : quoteQuery.isError && !quote ? (
        <InlineError
          error={quoteQuery.error}
          onRetry={() => void quoteQuery.refetch()}
        />
      ) : quote ? (
        <div className="min-w-0 space-y-3">
          <dl className="grid grid-cols-2 gap-2 text-xs">
            <div className="games-ticket-stat games-ticket-total">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">
                Entry fee per seat
              </dt>
              <dd
                data-testid="battle-quote-entry-fee"
                className="num mt-0.5 text-base font-bold text-text"
              >
                {formatUsd(quote.entry_fee_cents ?? 0)}
              </dd>
            </div>
            <div className="games-ticket-stat">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">
                Table · mode
              </dt>
              <dd className="mt-0.5 text-[11px] font-semibold text-text">
                {quote.opponents + 1} seats · {modeLabel(quote.mode)}
              </dd>
              <dd className="text-[10px] text-text3">
                {quote.eligible_bots.length} eligible bot
                {quote.eligible_bots.length === 1 ? '' : 's'}
              </dd>
            </div>
          </dl>

          <div className="min-w-0 space-y-1">
            <h3 className="text-[11px] font-semibold text-text2">Cases in order</h3>
            <ol className="flex flex-wrap gap-1.5">
              {quote.case_cards.map((card, index) => (
                <li
                  key={`${card.id}:${index}`}
                  data-testid="battle-quote-case"
                  className="games-quote-case min-w-0"
                  style={
                    {
                      '--games-accent': card.theme.accent || 'var(--color-game-cyan)',
                    } as CSSProperties
                  }
                  title={card.id}
                >
                  <span className="num font-semibold text-lavender">#{index + 1}</span>
                  <span className="max-w-[160px] truncate">{card.name}</span>
                  <span className="num text-text3">{formatUsd(card.price_cents)}</span>
                </li>
              ))}
            </ol>
          </div>

          <div className="min-w-0 space-y-1.5">
            <h3 className="text-[11px] font-semibold text-text2">Selected roster</h3>
            {quote.selected_bots.length === 0 ? (
              <p className="text-[11px] text-text3">No bots selected for this quote.</p>
            ) : (
              <ul data-testid="battle-quote-roster" className="space-y-1.5">
                {quote.selected_bots.map((bot, index) => (
                  <li
                    key={bot.firm_id}
                    data-testid="battle-quote-bot"
                    data-actor-id={bot.actor_id}
                    className="games-roster-row flex min-w-0 items-center gap-2.5 p-2"
                  >
                    <span
                      className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-white/10 text-[11px] font-bold text-white"
                      style={{ backgroundColor: bot.avatar_color }}
                      aria-hidden
                    >
                      {bot.initials}
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="flex flex-wrap items-center gap-1.5 text-xs font-semibold text-text">
                        <span className="truncate">Seat {index + 1} · {bot.name}</span>
                        <Badge tone="outline" className="px-1.5 py-0 text-micro normal-case">
                          {humanizeKey(bot.archetype)}
                        </Badge>
                      </p>
                      <p className="num mt-0.5 text-[10px] text-text3">
                        Vault {formatUsd(bot.vault_balance_cents)} · weekly budget left{' '}
                        {formatUsd(bot.weekly_budget_remaining_cents)}
                      </p>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {!quote.valid && quote.errors.length > 0 && (
            <div className="space-y-1.5">
              <p role="alert" className="text-[11px] font-semibold text-loss">
                Quote rejected by server validation:
              </p>
              <ul
                data-testid="battle-quote-errors"
                className="space-y-1.5"
              >
                {quote.errors.map((issue, index) => (
                  <li
                    key={`${issue.code}:${index}`}
                    data-testid="battle-quote-error"
                    className="games-preview-alert text-xs"
                  >
                    <p className="num text-[10px] font-semibold tracking-tight">
                      {issue.code}
                    </p>
                    <p className="mt-0.5 leading-snug">{issue.message}</p>
                    {issue.field && (
                      <p className="num mt-0.5 text-[10px] text-text3">
                        field: {issue.field}
                      </p>
                    )}
                  </li>
                ))}
              </ul>
            </div>
          )}

          {quoteQuery.isError && quote && (
            <InlineError
              error={quoteQuery.error}
              onRetry={() => void quoteQuery.refetch()}
            />
          )}
        </div>
      ) : null}

      {executeError != null && (
        <div
          role="alert"
          data-testid="battle-execute-error"
          className="games-preview-alert flex flex-wrap items-start justify-between gap-2 text-xs"
        >
          <div className="min-w-0 space-y-0.5">
            <p>{errorMessage(executeError)}</p>
            {executeApiError && (
              <p className="num text-[10px] font-semibold">{executeApiError.code}</p>
            )}
            {requestedBots != null && (
              <p className="num text-[10px]">
                requested {requestedBots} · available {availableBots ?? '—'}
              </p>
            )}
            {requiredCents != null && (
              <p className="num text-[10px]">
                required {formatUsd(requiredCents)} · available{' '}
                {formatUsd(availableCents ?? 0)}
              </p>
            )}
          </div>
          {retryExecute && (
            <Button variant="secondary" size="xs" onClick={retryExecute}>
              Retry
            </Button>
          )}
        </div>
      )}

      <Button
        variant="primary"
        fullWidth
        className="games-cta"
        loading={submitting}
        disabled={
          !request ||
          !quote?.valid ||
          !quote.can_execute ||
          quoteQuery.isFetching
        }
        onClick={() => void handleExecute()}
      >
        Execute battle
      </Button>

      {request && quote && !quote.can_execute && (
        <p className="text-center text-[10px] text-warn">
          Resolve the quote errors before executing. Entry fees come from your Vault
          wallet only; game winnings are items.
        </p>
      )}
    </section>
  )
}
