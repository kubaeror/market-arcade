import { useCallback, useMemo, useState, type ReactNode } from 'react'
import {
  AlertTriangle,
  Flame,
  FolderInput,
  Lock,
  RefreshCw,
  Tag,
  XCircle,
} from 'lucide-react'

import type { ContainerOpenResultResponse, ContainerOutcome } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, parseUsdToCents, pluralize } from '../../lib/format'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { isHitOutcome } from '../../lib/containers'
import { normalizeLockScope } from '../../lib/locks'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { selectAllScopeLabel } from '../../lib/pickerSelection'
import { ContainerOutcomeCard } from './ContainerOutcomeCard'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { Modal } from '../ui/Modal'
import { Select } from '../ui/Select'
import { Tooltip } from '../ui/Tooltip'

export interface OutcomeLookupEntry {
  name: string
  image: string
}

type ResultSort = 'value_desc' | 'value_asc' | 'rarity' | 'name'

const RESULTS_PAGE_SIZE = 60

const RESULT_SORTS: Array<{ value: ResultSort; label: string }> = [
  { value: 'value_desc', label: 'Value: high to low' },
  { value: 'value_asc', label: 'Value: low to high' },
  { value: 'rarity', label: 'Rarity' },
  { value: 'name', label: 'Name A–Z' },
]

function ResultAction({
  label,
  hint,
  disabled,
  onClick,
  icon,
  tone,
}: {
  label: string
  hint: string | null
  disabled: boolean
  onClick: () => void
  icon: ReactNode
  tone?: 'lavender' | 'lavender-dim'
}) {
  const button = (
    <Button
      variant="secondary"
      size="sm"
      disabled={disabled}
      onClick={onClick}
      leftIcon={icon}
      className={cn(tone === 'lavender' && 'border-lavender/35 text-lavender', tone === 'lavender-dim' && 'border-lavender-dim/35 text-lavender-dim')}
    >
      {label}
    </Button>
  )
  if (disabled && hint) {
    return (
      <Tooltip content={hint}>
        <span>{button}</span>
      </Tooltip>
    )
  }
  return button
}

/**
 * Container opening results: sortable/filterable outcome list with HIT
 * styling, checkbox selection and bulk actions (sell, list, move, keep) plus
 * Open again when supply remains.
 */
export function ContainerResultsModal({
  open,
  result,
  bigPullThresholdCents,
  outcomesLocked,
  lockScope,
  lookup,
  onClose,
  onSellSelected,
  onMoveSelected,
  onListSelected,
  onOpenAgain,
  openAgainDisabledReason,
}: {
  open: boolean
  result: ContainerOpenResultResponse | null
  bigPullThresholdCents: number
  outcomesLocked: boolean
  /** Platform scope of the output lock (defaults to `market`). */
  lockScope?: string | null
  lookup: Map<string, OutcomeLookupEntry>
  onClose: () => void
  onSellSelected: (outcomes: ContainerOutcome[]) => void
  onMoveSelected: (outcomes: ContainerOutcome[]) => void
  onListSelected: (outcomes: ContainerOutcome[]) => void
  onOpenAgain: () => void
  openAgainDisabledReason: string | null
}) {
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const [sort, setSort] = useState<ResultSort>('value_desc')
  const [hitsOnly, setHitsOnly] = useState(false)
  const [minValueDollars, setMinValueDollars] = useState('')
  const [skipAnimation, setSkipAnimation] = useState(false)
  const [page, setPage] = useState(0)

  useResetOnChange(open ? result : null, () => {
    if (open) {
      setSelected(new Set())
      setSort('value_desc')
      setHitsOnly(false)
      setMinValueDollars('')
      setPage(0)
    }
  })

  const indexed = useMemo(
    () => (result ? result.results.map((outcome, index) => ({ outcome, index })) : []),
    [result],
  )

  const nameFor = useCallback(
    (outcome: ContainerOutcome) =>
      itemDisplayName({
        display_name: outcome.display_name,
        name: lookup.get(outcome.sku)?.name,
        sku: outcome.sku,
        base_id: outcome.base_id,
      }),
    [lookup],
  )

  const filtered = useMemo(() => {
    const minCents = parseUsdToCents(minValueDollars) ?? 0
    return indexed
      .filter(({ outcome }) => {
        if (hitsOnly && !isHitOutcome(outcome, bigPullThresholdCents)) {
          return false
        }
        if (minCents > 0 && outcome.estimated_value_cents < minCents) {
          return false
        }
        return true
      })
      .sort((a, b) => {
        switch (sort) {
          case 'value_asc':
            return a.outcome.estimated_value_cents - b.outcome.estimated_value_cents
          case 'rarity':
            return (
              a.outcome.rarity.localeCompare(b.outcome.rarity) ||
              b.outcome.estimated_value_cents - a.outcome.estimated_value_cents
            )
          case 'name':
            return nameFor(a.outcome).localeCompare(nameFor(b.outcome))
          default:
            return b.outcome.estimated_value_cents - a.outcome.estimated_value_cents
        }
      })
  }, [indexed, hitsOnly, minValueDollars, sort, bigPullThresholdCents, nameFor])

  const pageCount = Math.max(1, Math.ceil(filtered.length / RESULTS_PAGE_SIZE))
  const safePage = Math.min(page, pageCount - 1)
  const pageStart = safePage * RESULTS_PAGE_SIZE
  const visible = filtered.slice(pageStart, pageStart + RESULTS_PAGE_SIZE)

  const selectedOutcomes = useMemo(
    () => indexed.filter(({ index }) => selected.has(index)).map(({ outcome }) => outcome),
    [indexed, selected],
  )

  if (!result) {
    return null
  }

  const toggle = (index: number) => {
    setSelected((current) => {
      const next = new Set(current)
      if (next.has(index)) {
        next.delete(index)
      } else {
        next.add(index)
      }
      return next
    })
  }

  const selectAllFiltered = () => {
    setSelected(new Set(filtered.map(({ index }) => index)))
  }

  const hasFilter = hitsOnly || minValueDollars.trim() !== ''
  const selectedCount = selectedOutcomes.length
  const selectedValueCents = selectedOutcomes.reduce(
    (sum, outcome) => sum + outcome.estimated_value_cents,
    0,
  )
  const scope = normalizeLockScope(lockScope) ?? 'market'
  const marketLocked = outcomesLocked && scope !== 'non_market'
  const nonMarketLocked = outcomesLocked && scope !== 'market'
  const lockPlatformCopy =
    marketLocked && nonMarketLocked
      ? 'Market and Vault/Trade'
      : marketLocked
        ? 'Market'
        : 'Vault/Trade'
  const marketLockReason = marketLocked
    ? `Outcomes are locked on Market until ${formatWorldTime(result.lock_until_ms)} — Market actions unlock after the timer.`
    : null
  const nonMarketLockReason = nonMarketLocked
    ? `Outcomes are locked on Vault/Trade until ${formatWorldTime(result.lock_until_ms)} — Vault/Trade actions unlock after the timer.`
    : null
  const noneSelected = 'Select at least one outcome first.'

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          {result.opened_qty > 1 ? `Opened ${result.opened_qty} containers` : 'Container opened'}
          {result.big_pulls > 0 && (
            <Badge tone="lavender" className="px-1.5 py-0 text-[10px]">
              <Flame className="size-3" aria-hidden /> {result.big_pulls} BIG PULL
              {result.big_pulls === 1 ? '' : 'S'}
            </Badge>
          )}
        </span>
      }
      description={result.message}
      size="xl"
      footer={
        <>
          <label className="mr-auto flex cursor-pointer items-center gap-2 text-[11px] text-text3">
            <input
              type="checkbox"
              checked={skipAnimation}
              onChange={(event) => setSkipAnimation(event.target.checked)}
              className="size-3.5 accent-lavender"
            />
            Skip animation
          </label>
          <Button variant="secondary" onClick={onClose}>
            Keep &amp; close
          </Button>
          {openAgainDisabledReason ? (
            <Tooltip content={openAgainDisabledReason}>
              <span>
                <Button variant="primary" disabled leftIcon={<RefreshCw className="size-3.5" />}>
                  Open again
                </Button>
              </span>
            </Tooltip>
          ) : (
            <Button variant="primary" onClick={onOpenAgain} leftIcon={<RefreshCw className="size-3.5" />}>
              Open again
            </Button>
          )}
        </>
      }
    >
      <div className="space-y-3">
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-micro tracking-wide text-text3 uppercase">Opened</p>
            <p className="num mt-0.5 text-sm font-semibold text-text">
              {result.opened_qty} · {result.consumed_keys} key
              {result.consumed_keys === 1 ? '' : 's'}
            </p>
          </div>
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-micro tracking-wide text-text3 uppercase">Total est. value</p>
            <p className="num mt-0.5 text-sm font-semibold text-lavender">
              {formatUsd(result.total_estimated_value_cents)}
            </p>
          </div>
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-micro tracking-wide text-text3 uppercase">Best outcome</p>
            <p className="num mt-0.5 text-sm font-semibold text-text">
              {formatUsd(result.best_value_cents)}
            </p>
          </div>
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-micro tracking-wide text-text3 uppercase">Lock</p>
            <p className="inline-flex items-center gap-1 text-[11px] text-warn">
              <Lock className="size-3" aria-hidden />{' '}
              {outcomesLocked
                ? `${lockPlatformCopy} until ${formatWorldTime(result.lock_until_ms)}`
                : 'Unlocked'}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Select
            aria-label="Sort results"
            size="sm"
            value={sort}
            onChange={(value) => {
              setSort(value as ResultSort)
              setPage(0)
            }}
            options={RESULT_SORTS}
            containerClassName="w-40"
          />
          <label className="inline-flex items-center gap-1.5 text-[11px] text-text2">
            <input
              type="checkbox"
              checked={hitsOnly}
              onChange={(event) => {
                setHitsOnly(event.target.checked)
                setPage(0)
              }}
              className="size-3.5 accent-lavender"
            />
            HIT only (≥ {formatUsd(bigPullThresholdCents)})
          </label>
          <label className="inline-flex items-center gap-1.5 text-[11px] text-text2">
            Min $
            <input
              type="text"
              inputMode="decimal"
              value={minValueDollars}
              onChange={(event) => {
                setMinValueDollars(event.target.value)
                setPage(0)
              }}
              placeholder="0.00"
              aria-label="Minimum result value in USD"
              className="num h-8 w-20 rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-lavender/50"
            />
          </label>
          <span className="num ml-auto text-[11px] text-text3">
            {filtered.length === 0
              ? `Showing 0 of ${result.results.length}`
              : `Showing ${pageStart + 1}–${Math.min(pageStart + RESULTS_PAGE_SIZE, filtered.length)} of ${filtered.length}${filtered.length === result.results.length ? '' : ` (filtered from ${result.results.length})`}`}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5 rounded-card border border-line bg-bg/45 px-2.5 py-2">
          <InventoryPickerToolbar
            className="mr-auto flex-1"
            onSelectAll={selectAllFiltered}
            onClear={() => setSelected(new Set())}
            selectLabel={selectAllScopeLabel(hasFilter)}
            selectDisabled={filtered.length === 0}
            clearDisabled={selectedCount === 0}
            selectedCount={selectedCount}
            totalCount={filtered.length}
            selectedValueCents={selectedValueCents}
          />
          <ResultAction
            label="Sell selected to VAULT730"
            icon={<Tag className="size-3.5" />}
            tone="lavender"
            disabled={selectedCount === 0 || nonMarketLocked}
            hint={nonMarketLocked ? nonMarketLockReason : noneSelected}
            onClick={() => onSellSelected(selectedOutcomes)}
          />
          <ResultAction
            label="List selected"
            icon={<Tag className="size-3.5" />}
            tone="lavender-dim"
            disabled={selectedCount === 0 || marketLocked}
            hint={marketLocked ? marketLockReason : noneSelected}
            onClick={() => onListSelected(selectedOutcomes)}
          />
          <ResultAction
            label="Move selected to locker"
            icon={<FolderInput className="size-3.5" />}
            disabled={selectedCount === 0}
            hint={noneSelected}
            onClick={() => onMoveSelected(selectedOutcomes)}
          />
          <Button
            variant="secondary"
            size="sm"
            onClick={onClose}
            leftIcon={<XCircle className="size-3.5" />}
          >
            Keep
          </Button>
        </div>

        {outcomesLocked && (
          <p className="flex items-start gap-1.5 text-[11px] text-warn">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            Unboxed items are locked on {lockPlatformCopy} until{' '}
            {formatWorldTime(result.lock_until_ms)}.
            {marketLocked
              ? ' They are available on Vault/Trade immediately (sell to VAULT730 or move to a locker now); Market listings unlock after the timer.'
              : ' Market actions remain available while they unlock here.'}
          </p>
        )}

        {filtered.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
            No outcomes match this filter. Clear the HIT / minimum value filter to see all{' '}
            {result.results.length} outcome{result.results.length === 1 ? '' : 's'}.
          </p>
        ) : (
          <>
            <div className="grid max-h-[min(48vh,460px)] grid-cols-1 gap-2 overflow-y-auto pr-0.5 sm:grid-cols-2">
              {visible.map(({ outcome, index }) => (
                <ContainerOutcomeCard
                  key={`${index}-${outcome.sku}`}
                  outcome={outcome}
                  index={index}
                  checked={selected.has(index)}
                  skipAnimation={skipAnimation}
                  bigPullThresholdCents={bigPullThresholdCents}
                  displayName={nameFor(outcome)}
                  image={
                    outcome.image || lookup.get(outcome.sku)?.image || null
                  }
                  onToggle={toggle}
                />
              ))}
            </div>
            {pageCount > 1 && (
              <div className="flex items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-2.5 py-2 text-[11px] text-text2">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={safePage === 0}
                  onClick={() => setPage(Math.max(0, safePage - 1))}
                >
                  Previous
                </Button>
                <span className="num text-text3">
                  Page {safePage + 1} / {pageCount}
                </span>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={safePage >= pageCount - 1}
                  onClick={() => setPage(Math.min(pageCount - 1, safePage + 1))}
                >
                  Next
                </Button>
              </div>
            )}
          </>
        )}

        <p className="num text-[10px] text-text3">
          Opened {result.opened_qty} · consumed {pluralize(result.consumed_containers, 'container')} and{' '}
          {pluralize(result.consumed_keys, 'key')} · total est. value{' '}
          {formatUsd(result.total_estimated_value_cents)} · best{' '}
          {formatUsd(result.best_value_cents)}
        </p>
      </div>
    </Modal>
  )
}
