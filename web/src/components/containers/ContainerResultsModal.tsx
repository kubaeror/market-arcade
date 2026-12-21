import { useEffect, useMemo, useState, type ReactNode } from 'react'
import {
  AlertTriangle,
  CheckSquare,
  Flame,
  FolderInput,
  Lock,
  RefreshCw,
  Tag,
  XCircle,
} from 'lucide-react'

import type { ContainerOpenResultResponse, ContainerOutcome } from '../../api/types'
import { rarityColor, rarityLabel } from '../../lib/catalogFacets'
import { cn } from '../../lib/cn'
import {
  formatFloatMicro,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { isHitOutcome } from '../../lib/containers'
import { prettySkuName } from '../../lib/skuDisplay'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { Select } from '../ui/Select'
import { Tooltip } from '../ui/Tooltip'

export interface OutcomeLookupEntry {
  name: string
  image: string
}

type ResultSort = 'value_desc' | 'value_asc' | 'rarity' | 'name'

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
  tone?: 'gold' | 'cyan'
}) {
  const button = (
    <Button
      variant="secondary"
      size="sm"
      disabled={disabled}
      onClick={onClick}
      leftIcon={icon}
      className={cn(tone === 'gold' && 'border-gold/35 text-gold', tone === 'cyan' && 'border-cyan/35 text-cyan')}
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

  useEffect(() => {
    if (open) {
      setSelected(new Set())
      setSort('value_desc')
      setHitsOnly(false)
      setMinValueDollars('')
    }
  }, [result, open])

  const indexed = useMemo(
    () => (result ? result.results.map((outcome, index) => ({ outcome, index })) : []),
    [result],
  )

  const nameFor = (outcome: ContainerOutcome) =>
    lookup.get(outcome.sku)?.name ?? prettySkuName(outcome.base_id || outcome.sku)

  const filtered = useMemo(() => {
    const minDollars = Number(minValueDollars)
    const minCents = Number.isFinite(minDollars) && minDollars > 0 ? Math.round(minDollars * 100) : 0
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [indexed, hitsOnly, minValueDollars, sort, bigPullThresholdCents, lookup])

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

  const selectedCount = selectedOutcomes.length
  const lockReason = outcomesLocked
    ? `Outcomes carry a reward lock until ${formatWorldTime(result.lock_until_ms)} — sell to VAULT730 after unlock.`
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
            <Badge tone="gold" className="px-1.5 py-0 text-[10px]">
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
              className="size-3.5 accent-gold"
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
            <p className="text-[9px] tracking-wide text-text3 uppercase">Opened</p>
            <p className="num mt-0.5 text-sm font-semibold text-text">
              {result.opened_qty} · {result.consumed_keys} key
              {result.consumed_keys === 1 ? '' : 's'}
            </p>
          </div>
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-[9px] tracking-wide text-text3 uppercase">Total est. value</p>
            <p className="num mt-0.5 text-sm font-semibold text-gold">
              {formatUsd(result.total_estimated_value_cents)}
            </p>
          </div>
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-[9px] tracking-wide text-text3 uppercase">Best outcome</p>
            <p className="num mt-0.5 text-sm font-semibold text-text">
              {formatUsd(result.best_value_cents)}
            </p>
          </div>
          <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
            <p className="text-[9px] tracking-wide text-text3 uppercase">Reward lock</p>
            <p className="inline-flex items-center gap-1 text-[11px] text-warn">
              <Lock className="size-3" aria-hidden /> Until {formatWorldTime(result.lock_until_ms)}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Select
            aria-label="Sort results"
            size="sm"
            value={sort}
            onChange={(value) => setSort(value as ResultSort)}
            options={RESULT_SORTS}
            containerClassName="w-40"
          />
          <label className="inline-flex items-center gap-1.5 text-[11px] text-text2">
            <input
              type="checkbox"
              checked={hitsOnly}
              onChange={(event) => setHitsOnly(event.target.checked)}
              className="size-3.5 accent-gold"
            />
            HIT only (≥ {formatUsd(bigPullThresholdCents)})
          </label>
          <label className="inline-flex items-center gap-1.5 text-[11px] text-text2">
            Min $
            <input
              type="text"
              inputMode="decimal"
              value={minValueDollars}
              onChange={(event) => setMinValueDollars(event.target.value.replace(/[^\d.]/g, ''))}
              placeholder="0.00"
              aria-label="Minimum result value in USD"
              className="num h-8 w-20 rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-gold/50"
            />
          </label>
          <span className="num ml-auto text-[11px] text-text3">
            Showing {filtered.length} of {result.results.length}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5 rounded-card border border-line bg-bg/45 px-2.5 py-2">
          <span className="mr-auto text-[11px] text-text3">
            <span className="num font-semibold text-gold">{selectedCount}</span> selected
          </span>
          <Button
            variant="ghost"
            size="sm"
            onClick={selectAllFiltered}
            leftIcon={<CheckSquare className="size-3.5" />}
          >
            Select shown
          </Button>
          <ResultAction
            label="Sell selected to VAULT730"
            icon={<Tag className="size-3.5" />}
            tone="gold"
            disabled={selectedCount === 0 || outcomesLocked}
            hint={outcomesLocked ? lockReason : noneSelected}
            onClick={() => onSellSelected(selectedOutcomes)}
          />
          <ResultAction
            label="List selected"
            icon={<Tag className="size-3.5" />}
            tone="cyan"
            disabled={selectedCount === 0}
            hint={noneSelected}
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
            Unboxed items are locked for a reward period. You can move them to a locker or open a
            Market ticket now; selling to VAULT730 unlocks after the timer.
          </p>
        )}

        {filtered.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
            No outcomes match this filter. Clear the HIT / minimum value filter to see all{' '}
            {result.results.length} outcome{result.results.length === 1 ? '' : 's'}.
          </p>
        ) : (
          <div className="grid max-h-[min(48vh,460px)] grid-cols-1 gap-2 overflow-y-auto pr-0.5 sm:grid-cols-2">
            {filtered.map(({ outcome, index }) => {
              const hit = isHitOutcome(outcome, bigPullThresholdCents)
              const checked = selected.has(index)
              const displayName = nameFor(outcome)
              const image = lookup.get(outcome.sku)?.image ?? null
              const color = rarityColor(outcome.rarity)
              const variant = [
                outcome.wear,
                outcome.edition && outcome.edition !== 'normal' ? outcome.edition : null,
                outcome.stat_trak ? 'StatTrak' : null,
              ]
                .filter(Boolean)
                .join(' · ')
              return (
                <div
                  key={`${index}-${outcome.sku}`}
                  className={cn(
                    'relative flex items-start gap-2.5 rounded-card border p-2.5 transition-colors',
                    hit
                      ? 'border-gold/50 bg-gold/[0.055] shadow-[0_0_0_1px_rgba(128,108,245,0.15)]'
                      : 'border-line bg-bg/40',
                    checked && 'border-gold/60 ring-1 ring-gold/30',
                    !skipAnimation && 'animate-slide-up',
                  )}
                  style={{
                    background: hit
                      ? undefined
                      : `radial-gradient(120% 140% at 0% 0%, ${color}14 0%, transparent 55%), #100f14`,
                  }}
                  data-testid="container-result"
                  data-hit={hit ? 'true' : 'false'}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() => toggle(index)}
                    aria-label={`Select ${displayName}`}
                    className="mt-1 size-4 shrink-0 accent-gold"
                  />
                  <span
                    className="relative flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                    style={{
                      background: `radial-gradient(100% 100% at 50% 0%, ${color}2e, #16141d 72%)`,
                    }}
                  >
                    <ItemImage image={image} alt={displayName} className="size-full p-1" glowColor={color} />
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="line-clamp-1 text-xs font-semibold text-text" title={displayName}>
                          {displayName}
                        </p>
                        <p className="mt-0.5 truncate text-[10px] text-text3">
                          {variant || 'Stackable item'}
                          {outcome.float_micro != null ? ` · ${formatFloatMicro(outcome.float_micro)}` : ''}
                          {outcome.pattern_label ? ` · ${outcome.pattern_label}` : ''}
                        </p>
                      </div>
                      <span className="num shrink-0 text-sm font-bold text-text">
                        {formatUsd(outcome.estimated_value_cents)}
                      </span>
                    </div>
                    <div className="mt-1.5 flex flex-wrap items-center gap-1">
                      <RarityPill
                        label={rarityLabel(outcome.rarity)}
                        color={color}
                        className="px-1.5 py-0 text-[9px]"
                      />
                      {hit && (
                        <Badge tone="gold" className="px-1.5 py-0 text-[9px] font-bold">
                          <Flame className="size-2.5" aria-hidden /> HIT
                          {outcome.big_pull ? ' · BIG PULL' : ''}
                        </Badge>
                      )}
                      {outcome.stat_trak && (
                        <Badge tone="cyan" className="px-1.5 py-0 text-[9px]">StatTrak</Badge>
                      )}
                      {outcome.is_rare_special && (
                        <Badge tone="gold" className="px-1.5 py-0 text-[9px]">Rare special</Badge>
                      )}
                      <Badge tone="neutral" className="px-1.5 py-0 text-[9px]">
                        {humanizeKey(outcome.group)}
                      </Badge>
                    </div>
                    {outcome.instance_id && (
                      <p className="num mt-1 truncate text-[9px] text-text3">{outcome.instance_id}</p>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        )}

        <p className="num text-[10px] text-text3">
          Opened {result.opened_qty} · consumed {result.consumed_containers} container(s) and{' '}
          {result.consumed_keys} key(s) · total est. value{' '}
          {formatUsd(result.total_estimated_value_cents)} · best{' '}
          {formatUsd(result.best_value_cents)}
        </p>
      </div>
    </Modal>
  )
}
