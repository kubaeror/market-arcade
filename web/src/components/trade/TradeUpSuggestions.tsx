import { useQuery } from '@tanstack/react-query'
import { ArrowUpRight, Sparkles, Wand2 } from 'lucide-react'

import { exchangeApi } from '../../api/endpoints'
import type { ExchangePreview, TradeSuggestRequest, TradeSuggestion } from '../../api/types'
import { queryKeys } from '../../api/queryKeys'
import { selectionUnitCount, type ItemSelection } from '../../lib/items'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { cn } from '../../lib/cn'
import { ItemImage } from '../ui/ItemImage'
import { Skeleton } from '../ui/Skeleton'
import { InlineError } from '../ui/States'

export interface TradeUpSuggestionsProps {
  partnerId: string
  give: ItemSelection
  preview: ExchangePreview | null
  onApply: (receive: ItemSelection, profileTopupCents: number) => void
  onCoverCounter: (cents: number) => void
}

function suggestionSelection(suggestion: TradeSuggestion): ItemSelection {
  return {
    instances: suggestion.receive_instances,
    stacks: suggestion.receive_stacks,
  }
}

function SuggestionCard({
  suggestion,
  onApply,
}: {
  suggestion: TradeSuggestion
  onApply: (suggestion: TradeSuggestion) => void
}) {
  const primary = suggestion.receive_items[0]
  const primaryName = primary
    ? itemDisplayName({ name: primary.name, base_name: primary.base_name, sku: primary.sku })
    : null
  const extraCount = Math.max(0, suggestion.receive_items.length - 1)
  return (
    <article
      className="flex min-w-0 items-center gap-2 rounded-inner border border-line bg-bg/45 p-2"
      data-testid="trade-suggestion-card"
    >
      <div
        className="flex size-[54px] shrink-0 items-center justify-center rounded-md border border-line bg-canvas/70"
        style={{
          background: primary
            ? `radial-gradient(80% 80% at 50% 40%, ${primary.rarity_color}26, rgba(28,26,36,0.7) 80%)`
            : undefined,
        }}
      >
        {primary && (
          <ItemImage
            image={primary.image}
            alt={primaryName ?? 'Suggested item'}
            className="size-full p-1"
            glowColor={primary.rarity_color}
          />
        )}
      </div>
      <div className="min-w-0 flex-1">
        <p className="truncate text-[12px] font-semibold text-white" title={primaryName ?? ''}>
          {primaryName ?? 'Receive bundle'}
          {extraCount > 0 ? ` +${extraCount}` : ''}
        </p>
        <p className="num mt-0.5 text-body-lg font-semibold text-mint">
          {formatUsd(suggestion.partner_value_cents)}
        </p>
        <p className="num mt-0.5 text-micro text-text3">
          {suggestion.profile_topup_cents > 0
            ? `Top up ${formatUsd(suggestion.profile_topup_cents)}`
            : 'No top-up needed'}
          {suggestion.commission_cents > 0
            ? ` · fee ${formatUsd(suggestion.commission_cents)}`
            : ''}
        </p>
      </div>
      <button
        type="button"
        onClick={() => onApply(suggestion)}
        aria-label={`Apply ${primaryName ?? 'suggestion'} · ${formatUsd(suggestion.partner_value_cents)}`}
        className="h-7 shrink-0 rounded-md border border-purple/45 bg-purple/15 px-2 text-body-lg font-semibold text-lavender transition-colors hover:bg-purple/25"
      >
        Apply
      </button>
    </article>
  )
}

/** "What you can get" / "Trade up to" panel backed by the server suggest API. */
export function TradeUpSuggestions({
  partnerId,
  give,
  preview,
  onApply,
  onCoverCounter,
}: TradeUpSuggestionsProps) {
  const giveCount = selectionUnitCount(give)
  const body: TradeSuggestRequest = {
    partner: partnerId,
    give_instances: give.instances,
    give_stacks: give.stacks,
    limit: 6,
  }
  const signature = JSON.stringify(body)
  const suggestQuery = useQuery({
    queryKey: [...queryKeys.exchange, 'suggest', signature] as const,
    queryFn: () => exchangeApi.suggest(body),
    enabled: giveCount > 0,
    staleTime: 5_000,
  })
  const data = suggestQuery.data
  const counterCents =
    preview?.decision === 'counter' ? (preview.counter_profile_topup_cents ?? null) : null
  const applySuggestion = (suggestion: TradeSuggestion) => {
    onApply(suggestionSelection(suggestion), suggestion.profile_topup_cents)
  }

  return (
    <section
      aria-label="What you can get"
      data-testid="trade-up-suggestions"
      className="rounded-panel border border-line bg-surface px-3 py-2.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-1.5 font-display text-sm font-semibold text-white">
          <Sparkles className="size-4 text-lavender" aria-hidden />
          What you can get / Trade up to
        </h2>
        {counterCents != null && counterCents > 0 && (
          <button
            type="button"
            onClick={() => onCoverCounter(counterCents)}
            className="inline-flex h-8 items-center gap-1 rounded-control border border-mint/35 bg-mint/10 px-2.5 text-body-lg font-semibold text-mint transition-colors hover:bg-mint/20"
          >
            <Wand2 className="size-3.5" aria-hidden /> Cover difference ({formatUsd(counterCents)})
          </button>
        )}
      </div>
      {giveCount === 0 ? (
        <p className="mt-2 text-body-lg text-text3">
          Select items from your inventory to see server-priced receive suggestions and one-click
          upgrades.
        </p>
      ) : suggestQuery.isLoading && !data ? (
        <div className="mt-2 grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 3 }).map((_, index) => (
            <Skeleton key={index} className="h-[70px] rounded-inner" />
          ))}
        </div>
      ) : suggestQuery.isError && !data ? (
        <div className="mt-2">
          <InlineError
            error={suggestQuery.error}
            onRetry={() => void suggestQuery.refetch()}
          />
        </div>
      ) : data ? (
        <div className="mt-2 space-y-2.5">
          <div>
            <p className="mb-1.5 flex items-center gap-1 text-micro font-semibold tracking-wide text-text3 uppercase">
              <ArrowUpRight className="size-3" aria-hidden /> What you can get
            </p>
            {data.suggestions.length === 0 ? (
              <p className="text-body-lg text-text3">
                No affordable receive combination fits this give selection and budget.
              </p>
            ) : (
              <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
                {data.suggestions.map((suggestion, index) => (
                  <SuggestionCard
                    key={`${suggestion.kind}:${suggestion.receive_instances.join(',')}:${suggestion.receive_stacks
                      .map((line) => `${line.sku}x${line.qty}`)
                      .join(',')}:${index}`}
                    suggestion={suggestion}
                    onApply={applySuggestion}
                  />
                ))}
              </div>
            )}
          </div>
          {data.upgrade_targets.length > 0 && (
            <div>
              <p className="mb-1.5 text-micro font-semibold tracking-wide text-text3 uppercase">
                Trade up to
              </p>
              <div className={cn('grid gap-2 sm:grid-cols-2 xl:grid-cols-3')}>
                {data.upgrade_targets.map((suggestion, index) => (
                  <SuggestionCard
                    key={`upgrade:${suggestion.receive_instances.join(',')}:${suggestion.receive_stacks
                      .map((line) => `${line.sku}x${line.qty}`)
                      .join(',')}:${index}`}
                    suggestion={suggestion}
                    onApply={applySuggestion}
                  />
                ))}
              </div>
            </div>
          )}
          <p className="num text-micro text-text3">
            Server valuation · give {formatUsd(data.give_value_cents)} · top-up budget{' '}
            {formatUsd(data.topup_budget_cents)}
          </p>
        </div>
      ) : null}
    </section>
  )
}
