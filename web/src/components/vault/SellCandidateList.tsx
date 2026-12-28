import { useState } from 'react'
import { ChevronDown, ChevronUp } from 'lucide-react'

import type { SellCandidate } from '../../lib/sell'
import type { SellGroup, SellIntakeMap, SellSelectionMap } from '../../lib/sellGroups'
import {
  sellCandidateBlockedReason,
  sellCandidateSelectedQty,
  sellCandidateUnits,
  sellGroupAvailableQty,
  sellGroupBlockedReason,
  sellGroupFullyBlocked,
  sellGroupSelectedQty,
  sellGroupSelectedValueCents,
} from '../../lib/sellGroups'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  lockAriaLabel,
  lockShortLabel,
} from '../../lib/locks'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemTradable,
} from '../../lib/tradability'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { SelectCheckbox } from '../inventory/InventoryTileParts'
import { IntakeStateBadge } from './IntakeParts'

const DEFAULT_RARITY_COLOR = '#888888'

function groupCheckboxLabel(
  group: SellGroup,
  worldTimeMs: number,
): string {
  if (group.candidates.length > 1) {
    return `Select ${group.displayName} ×${formatQty(group.totalQty)}`
  }
  const candidate = group.candidates[0]
  if (!candidate) {
    return `Select ${group.displayName}`
  }
  const tradable = isItemTradable(candidate)
  const available = isAvailableForNonMarket(candidate, worldTimeMs)
  const listed = isListedOrEscrowed(candidate)
  const lockTitle = listed ? 'Listed in open order' : lockAriaLabel(candidate, worldTimeMs) ?? undefined
  return `Select ${group.displayName}${tradable ? '' : ' (not tradable)'}${
    available ? '' : ` (${lockTitle ?? 'unavailable'})`
  }`
}

export function SellCandidateList({
  candidates,
  groups,
  worldTimeMs = 0,
  selection,
  submitting,
  search,
  setSearch,
  onToggleGroup,
  onGroupQty,
  onToggleCandidate,
  onClear,
  onSelectAll,
  selectLabel,
  selectAllDisabled,
  clearDisabled,
  intakeBySku,
  selectedUnits,
  selectedValueCents,
  previewQuoteBySku,
}: {
  candidates: SellCandidate[]
  groups: SellGroup[]
  worldTimeMs?: number
  selection: SellSelectionMap
  submitting: boolean
  search: string
  setSearch: (value: string) => void
  onToggleGroup: (group: SellGroup) => void
  onGroupQty: (group: SellGroup, qty: number) => void
  onToggleCandidate: (candidate: SellCandidate) => void
  onClear: () => void
  onSelectAll: () => void
  selectLabel: string
  selectAllDisabled: boolean
  clearDisabled: boolean
  intakeBySku: SellIntakeMap
  selectedUnits: number
  selectedValueCents: number
  previewQuoteBySku?: ReadonlyMap<string, number>
}) {
  const [expandedSkus, setExpandedSkus] = useState<Record<string, boolean>>({})
  const options = { nowMs: worldTimeMs, intakeBySku }

  const toggleExpanded = (sku: string) => {
    setExpandedSkus((current) => ({ ...current, [sku]: !current[sku] }))
  }

  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="micro-label text-text3">Owned items</span>
        <InventoryPickerToolbar
          className="flex-1 justify-end"
          onSelectAll={onSelectAll}
          onClear={onClear}
          selectLabel={selectLabel}
          selectDisabled={selectAllDisabled || submitting}
          clearDisabled={clearDisabled}
          selectedCount={selectedUnits}
          selectedValueCents={selectedValueCents}
          disabled={submitting}
        />
      </div>

      {candidates.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
          You don&apos;t own any items for this SKU yet.
        </p>
      ) : (
        <div className="space-y-2">
          {candidates.length > 5 && (
            <SearchInput
              value={search}
              onChange={setSearch}
              placeholder="Search owned items…"
              inputSize="sm"
            />
          )}
          {groups.length === 0 ? (
            <p className="rounded-card border border-dashed border-line px-4 py-6 text-center text-xs text-text3">
              No owned items match this search.
            </p>
          ) : (
            <div className="max-h-[min(46vh,420px)] space-y-1.5 overflow-y-auto pr-0.5">
              {groups.map((group) => {
                const expanded = Boolean(expandedSkus[group.sku])
                const intakeStatus = intakeBySku.get(group.sku)
                const selectedQty = sellGroupSelectedQty(group, selection, options)
                const selectedValueCents = sellGroupSelectedValueCents(group, selection, options)
                const availableQty = sellGroupAvailableQty(group, options)
                const fullyBlocked = sellGroupFullyBlocked(group, options)
                const blockedReason = fullyBlocked ? sellGroupBlockedReason(group, options) : null
                const quote = previewQuoteBySku?.get(group.sku)
                const single = group.candidates.length === 1
                const first = group.candidates[0]
                const listed = single ? isListedOrEscrowed(first!) : group.listedCount > 0
                const tradable = single ? isItemTradable(first!) : group.nonTradableCount === 0
                const available = single ? isAvailableForNonMarket(first!, worldTimeMs) : availableQty > 0
                const lockLabel = single && !isListedOrEscrowed(first!)
                  ? lockShortLabel(first!, worldTimeMs)
                  : null
                const lockTitle = single
                  ? isListedOrEscrowed(first!)
                    ? 'Listed in open order'
                    : lockAriaLabel(first!, worldTimeMs) ?? undefined
                  : undefined
                const partialBlockedNote =
                  !fullyBlocked && group.blockedCount > 0
                    ? `${group.blockedCount} of ${group.totalCount} entries unavailable for Vault sell (locked, listed, non-tradable or intake blocked) — expand for details.`
                    : null
                const groupNote = blockedReason ?? partialBlockedNote
                const checkboxLabel = groupCheckboxLabel(group, worldTimeMs)
                const rangeLabel =
                  group.minUnitValueCents === group.maxUnitValueCents
                    ? formatUsd(group.minUnitValueCents)
                    : `${formatUsd(group.minUnitValueCents)} – ${formatUsd(group.maxUnitValueCents)}`
                return (
                  <div
                    key={group.sku}
                    data-testid="sell-group"
                    data-sku={group.sku}
                    className={cn(
                      'rounded-card border p-2 transition-colors',
                      fullyBlocked
                        ? 'border-line/70 bg-bg/30 opacity-80'
                        : selectedQty > 0
                          ? 'border-lavender/35 bg-lavender/[0.04]'
                          : 'border-line bg-bg/40',
                    )}
                  >
                    <div className="flex items-start gap-2.5">
                      <span className="mt-1 shrink-0">
                        <SelectCheckbox
                          checked={selectedQty > 0 && selectedQty >= availableQty}
                          indeterminate={selectedQty > 0 && selectedQty < availableQty}
                          disabled={submitting || fullyBlocked}
                          label={checkboxLabel}
                          onChange={() => onToggleGroup(group)}
                        />
                      </span>
                      <span
                        className="size-11 shrink-0 overflow-hidden rounded-lg border border-line bg-bg"
                        style={{
                          background: `radial-gradient(100% 100% at 50% 0%, ${(first?.rarityColor ?? DEFAULT_RARITY_COLOR)}2c, var(--color-hero-to) 72%)`,
                        }}
                      >
                        <ItemImage
                          image={first?.image ?? ''}
                          alt={group.displayName}
                          className="size-full p-1"
                        />
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                          <span
                            className="truncate text-xs font-semibold text-text"
                            data-testid="sell-group-title"
                            title={group.displayName}
                          >
                            {group.displayName} ×{formatQty(group.totalQty)}
                          </span>
                          {intakeStatus && (
                            <span className="hidden sm:inline-flex">
                              <IntakeStateBadge state={intakeStatus.intake_state} scope="SKU" />
                            </span>
                          )}
                          {!tradable &&
                            (single ? (
                              <Badge tone="neutral" title={NON_TRADABLE_REASON}>
                                {NOT_TRADABLE_LABEL}
                              </Badge>
                            ) : (
                              <Badge tone="neutral" title={NON_TRADABLE_REASON}>
                                {group.nonTradableCount} {NOT_TRADABLE_LABEL.toLowerCase()}
                              </Badge>
                            ))}
                          {listed && (
                            <Badge tone="warn">
                              Listed
                              {!single && group.listedCount > 1 ? ` (${group.listedCount})` : ''}
                            </Badge>
                          )}
                          {!listed && lockLabel && (
                            <Badge
                              tone={available ? 'outline' : 'warn'}
                              title={lockTitle}
                              aria-label={lockTitle}
                            >
                              {lockLabel}
                            </Badge>
                          )}
                          {!single && group.lockedCount > 0 && (
                            <Badge
                              tone="warn"
                              title={`${group.lockedCount} entr${group.lockedCount === 1 ? 'y' : 'ies'} locked on Market or Vault/Trade.`}
                            >
                              Locked
                              {group.lockedCount > 1 ? ` (${group.lockedCount})` : ''}
                            </Badge>
                          )}
                          {group.promoCount > 0 && (
                            <Badge
                              tone="lavender"
                              title="Promo-purchased units remain sellable, but Vault buyback is capped at the guarded promo basis."
                            >
                              Promo · buyback capped
                            </Badge>
                          )}
                        </div>
                        <p className="mt-0.5 truncate text-micro text-text3">
                          {single && first
                            ? `${first.variantLine} · ${formatUsd(first.unitValueCents)} FVM`
                            : `${group.totalCount} entries · ${rangeLabel} FVM`}
                        </p>
                        {groupNote && (
                          <p role="note" className="mt-1 text-micro text-warn">
                            {groupNote}
                          </p>
                        )}
                        <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1">
                          <p
                            data-testid="sell-group-total"
                            className="num text-micro font-medium text-lavender"
                          >
                            Group total {formatUsd(selectedValueCents)}
                          </p>
                          {quote != null && (
                            <span
                              data-testid="sell-group-quote"
                              className="num text-micro text-profit"
                            >
                              Quote {formatUsd(quote)}
                            </span>
                          )}
                          {selectedQty > 0 && (
                            <span className="num text-micro text-text3">
                              {formatQty(selectedQty)} of {formatQty(availableQty)} selected
                            </span>
                          )}
                          {selectedQty === 0 && !fullyBlocked && (
                            <span className="num text-micro text-text3">
                              {formatQty(availableQty)} available
                            </span>
                          )}
                        </div>
                        {group.candidates.length > 1 && (
                          <button
                            type="button"
                            onClick={() => toggleExpanded(group.sku)}
                            aria-expanded={expanded}
                            className="mt-1.5 inline-flex items-center gap-1 rounded-lg border border-line bg-raised/70 px-2 py-1 text-micro font-medium text-text2 transition-colors hover:border-lavender/40 hover:text-lavender"
                          >
                            {expanded ? (
                              <>
                                Hide entries <ChevronUp className="size-3" aria-hidden />
                              </>
                            ) : (
                              <>
                                Show {group.candidates.length} entries{' '}
                                <ChevronDown className="size-3" aria-hidden />
                              </>
                            )}
                          </button>
                        )}
                      </div>
                      <div className="shrink-0 text-right">
                        {selectedQty > 0 && availableQty > 1 ? (
                          <div className="w-[168px]">
                            <QuantityStepper
                              value={Math.min(availableQty, Math.max(1, selectedQty))}
                              min={1}
                              max={availableQty}
                              onChange={(value) => onGroupQty(group, value)}
                              label={`Sell quantity for ${group.displayName}`}
                              disabled={submitting}
                              showSlider={availableQty > 5}
                              presets={[1, 5, 10].filter(
                                (preset) =>
                                  preset < availableQty && preset !== selectedQty,
                              )}
                            />
                          </div>
                        ) : (
                          <span className="num text-micro text-text3">
                            {group.totalCount > 1
                              ? `${group.totalCount} entries`
                              : first?.kind === 'stack'
                                ? `${formatQty(group.totalQty)} in stack`
                                : 'Unique ×1'}
                          </span>
                        )}
                      </div>
                    </div>

                    {expanded && (
                      <div className="mt-2 space-y-1 border-t border-line pt-2">
                        {group.candidates.map((candidate) => {
                          const candidateBlocked = sellCandidateBlockedReason(
                            candidate,
                            intakeBySku.get(candidate.sku),
                            worldTimeMs,
                          )
                          const candidateQty = sellCandidateSelectedQty(candidate, selection, options)
                          const candidateLock = isListedOrEscrowed(candidate)
                            ? 'Listed'
                            : lockShortLabel(candidate, worldTimeMs)
                          const units = sellCandidateUnits(candidate)
                          return (
                            <div
                              key={candidate.key}
                              data-testid="sell-group-entry"
                              className={cn(
                                'flex flex-wrap items-center gap-x-2 gap-y-1 rounded-lg border px-2 py-1.5 text-micro',
                                candidateBlocked
                                  ? 'border-line/70 bg-bg/30 opacity-70'
                                  : candidateQty > 0
                                    ? 'border-lavender/30 bg-lavender/[0.03]'
                                    : 'border-line/80 bg-bg/40',
                              )}
                            >
                              <SelectCheckbox
                                checked={candidateQty > 0 && candidateQty >= units}
                                indeterminate={candidateQty > 0 && candidateQty < units}
                                disabled={submitting || candidateBlocked != null}
                                label={`Select ${candidate.name}${
                                  candidate.kind === 'stack'
                                    ? ` (${formatQty(candidate.available)} in stack)`
                                    : candidate.variantLine
                                      ? ` (${candidate.variantLine})`
                                      : ''
                                }`}
                                onChange={() => onToggleCandidate(candidate)}
                              />
                              <span className="min-w-0 flex-1 truncate text-text2" title={candidate.variantLine}>
                                {candidate.variantLine || (candidate.kind === 'stack' ? 'Stack' : 'Unique')}
                              </span>
                              {candidate.promoPurchase && (
                                <Badge tone="lavender" className="px-1.5 py-0 text-micro">
                                  Promo
                                </Badge>
                              )}
                              {!isItemTradable(candidate) && (
                                <Badge tone="neutral" title={NON_TRADABLE_REASON} className="px-1.5 py-0 text-micro">
                                  {NOT_TRADABLE_LABEL}
                                </Badge>
                              )}
                              {candidateLock && (
                                <Badge
                                  tone={candidateBlocked ? 'warn' : 'outline'}
                                  title={candidateBlocked ?? undefined}
                                  className="px-1.5 py-0 text-micro"
                                >
                                  {candidateLock}
                                </Badge>
                              )}
                              <span className="num ml-auto shrink-0 text-text">
                                {formatUsd(candidate.unitValueCents)}
                              </span>
                            </div>
                          )
                        })}
                      </div>
                    )}
                  </div>
                )
              })}
            </div>
          )}
        </div>
      )}
    </>
  )
}
