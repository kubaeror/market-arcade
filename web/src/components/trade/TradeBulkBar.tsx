import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { CheckSquare, Eraser, ListChecks } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { exchangeApi } from '../../api/endpoints'
import type { ExchangePreview, TradeSelectBudgetResponse } from '../../api/types'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import type { ItemSelection } from '../../lib/items'
import { Button } from '../ui/Button'
import { FilterField } from '../ui/Filters'
import { Select } from '../ui/Select'
import { useToast } from '../ui/ToastContext'

export interface TradeBulkBarProps {
  partnerId: string
  categories: string[]
  preview: ExchangePreview | null
  receiveCount: number
  giveCount: number
  bulkMode: boolean
  onToggleBulkMode: (next: boolean) => void
  onSelectAllVisible: () => void
  onClear: () => void
  onApplyBudgetSelection: (selection: ItemSelection, response: TradeSelectBudgetResponse) => void
}

/** Bulk selection / budget tray for both site and inventory books. */
export function TradeBulkBar({
  partnerId,
  categories,
  preview,
  receiveCount,
  giveCount,
  bulkMode,
  onToggleBulkMode,
  onSelectAllVisible,
  onClear,
  onApplyBudgetSelection,
}: TradeBulkBarProps) {
  const toast = useToast()
  const [side, setSide] = useState<'receive' | 'give'>('receive')
  const [maxPerCategory, setMaxPerCategory] = useState('2')
  const [budget, setBudget] = useState('')
  const [lastSummary, setLastSummary] = useState('')

  const mutation = useMutation({
    mutationFn: () => {
      const trimmedBudget = budget.trim()
      const budgetCents = trimmedBudget ? parseUsdToCents(trimmedBudget) : undefined
      if (trimmedBudget && budgetCents == null) {
        throw new Error('Enter a budget like 25.00 or leave it empty')
      }
      return exchangeApi.selectBudget({
        partner: partnerId,
        side,
        budget_cents: budgetCents ?? undefined,
        max_per_category: Number.parseInt(maxPerCategory, 10) || 2,
        categories:
          side === 'receive' && categories.length > 0 ? categories : undefined,
        qty: 1,
      })
    },
    onSuccess: (response) => {
      onApplyBudgetSelection(
        { instances: response.selected_instances, stacks: response.selected_stacks },
        response,
      )
      const summary = `${response.selected_units} item${response.selected_units === 1 ? '' : 's'} · ${formatUsd(response.total_value_cents)} of ${formatUsd(response.budget_cents)}`
      setLastSummary(summary)
      toast.success(`Selected all items within budget (${summary}).`, 'Bulk selection')
    },
    onError: (error) => {
      toast.error(errorMessage(error), 'Bulk selection failed')
    },
  })

  const nothingSelected = receiveCount === 0 && giveCount === 0

  return (
    <section
      aria-label="Bulk selection"
      data-testid="trade-bulk-bar"
      className="rounded-panel border border-line bg-surface px-3 py-2"
    >
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant={bulkMode ? 'active' : 'secondary'}
          size="sm"
          aria-pressed={bulkMode}
          onClick={() => onToggleBulkMode(!bulkMode)}
          leftIcon={<CheckSquare className="size-3.5" aria-hidden />}
        >
          Bulk select
        </Button>
        <span className="num text-micro text-text3">
          <span className="font-semibold text-text2">{giveCount}</span> inventory ·{' '}
          <span className="font-semibold text-text2">{receiveCount}</span> site selected
        </span>
        {preview && (
          <span className="num text-micro text-text3">
            You give <span className="text-text2">{formatUsd(preview.profile_gives_value_cents)}</span>{' '}
            · receive <span className="text-mint">{formatUsd(preview.partner_gives_value_cents)}</span>
          </span>
        )}
        <div className="ml-auto flex flex-wrap items-center gap-1.5">
          <Button
            variant="secondary"
            size="sm"
            onClick={onSelectAllVisible}
            leftIcon={<ListChecks className="size-3.5" aria-hidden />}
          >
            Select all visible
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={onClear}
            disabled={nothingSelected}
            leftIcon={<Eraser className="size-3.5" aria-hidden />}
          >
            Clear
          </Button>
        </div>
      </div>
      <div className="mt-2 flex flex-wrap items-end gap-2">
        <div className="w-[124px]">
          <FilterField label="Side">
            <Select
              aria-label="Bulk selection side"
              size="sm"
              value={side}
              onChange={(value) => setSide(value === 'give' ? 'give' : 'receive')}
              options={[
                { value: 'receive', label: 'Site book' },
                { value: 'give', label: 'My inventory' },
              ]}
            />
          </FilterField>
        </div>
        <div className="w-[128px]">
          <FilterField label="Budget ($, optional)">
            <input
              value={budget}
              onChange={(event) => setBudget(event.target.value)}
              inputMode="decimal"
              placeholder="Vault balance"
              aria-label="Bulk budget"
              className="num h-8 w-full rounded-control border border-line bg-bg/80 px-2 text-xs text-text outline-none focus:border-purple/60"
            />
          </FilterField>
        </div>
        <div className="w-[110px]">
          <FilterField label="Per category">
            <Select
              aria-label="Max selected per category"
              size="sm"
              value={maxPerCategory}
              onChange={setMaxPerCategory}
              options={[
                { value: '1', label: '1 item' },
                { value: '2', label: '2 items' },
                { value: '3', label: '3 items' },
                { value: '5', label: '5 items' },
                { value: '10', label: '10 items' },
              ]}
            />
          </FilterField>
        </div>
        <Button
          variant="secondary"
          size="sm"
          onClick={() => mutation.mutate()}
          disabled={mutation.isPending}
          loading={mutation.isPending}
        >
          Select all within budget
        </Button>
        {lastSummary && (
          <span className="num text-micro text-text3" role="status">
            Last selection: {lastSummary}
          </span>
        )}
      </div>
    </section>
  )
}
