import type { SellCandidate } from '../../lib/sell'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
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
import { Badge, RarityPill } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { IntakeStateBadge } from './IntakeParts'

export function SellCandidateList({
  candidates,
  worldTimeMs = 0,
  visibleCandidates,
  selection,
  submitting,
  search,
  setSearch,
  onToggle,
  onStackQty,
  onClear,
  onSelectAll,
  selectLabel,
  selectAllDisabled,
  clearDisabled,
  intakeBySku,
}: {
  candidates: SellCandidate[]
  visibleCandidates: SellCandidate[]
  worldTimeMs?: number
  selection: Record<string, number>
  submitting: boolean
  search: string
  setSearch: (value: string) => void
  onToggle: (candidate: SellCandidate) => void
  onStackQty: (candidate: SellCandidate, qty: number) => void
  onClear: () => void
  onSelectAll: () => void
  selectLabel: string
  selectAllDisabled: boolean
  clearDisabled: boolean
  intakeBySku: Map<string, { intake_state: string; category_state: string }>
}) {
  const toggleCandidate = onToggle
  const setStackQty = onStackQty
  const selectedUnits = candidates.reduce((sum, candidate) => {
    const qty = Math.max(0, selection[candidate.key] ?? 0)
    return sum + qty
  }, 0)
  const selectedValueCents = candidates.reduce((sum, candidate) => {
    const qty = Math.max(0, selection[candidate.key] ?? 0)
    return sum + qty * candidate.unitValueCents
  }, 0)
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
              <div className="max-h-[min(46vh,420px)] space-y-1.5 overflow-y-auto pr-0.5">
                {visibleCandidates.map((candidate) => {
                  const displayName = itemDisplayName({ name: candidate.name, sku: candidate.sku })
                  const qty = selection[candidate.key] ?? 0
                  const selected = qty > 0
                  const tradable = isItemTradable(candidate)
                  const listed = isListedOrEscrowed(candidate)
                  const available = isAvailableForNonMarket(candidate, worldTimeMs)
                  const rowDisabled = !available || !tradable || submitting
                  const lockLabel = lockShortLabel(candidate, worldTimeMs)
                  const lockTitle = listed
                    ? 'Listed in open order'
                    : lockAriaLabel(candidate, worldTimeMs) ?? undefined
                  const intakeStatus = intakeBySku.get(candidate.sku)
                  return (
                    <div
                      key={candidate.key}
                      className={cn(
                        'rounded-card border p-2 transition-colors',
                        !available || !tradable
                          ? 'border-line/70 bg-bg/30 opacity-65'
                          : selected
                            ? 'border-lavender/35 bg-lavender/[0.04]'
                            : 'border-line bg-bg/40',
                      )}
                    >
                      <div className="flex items-start gap-2.5">
                        <input
                          type="checkbox"
                          checked={selected}
                          disabled={rowDisabled}
                          onChange={() => toggleCandidate(candidate)}
                          aria-label={`Select ${displayName}${tradable ? '' : ' (not tradable)'}${
                            available ? '' : ` (${lockTitle ?? 'unavailable'})`
                          }`}
                          title={!tradable ? NON_TRADABLE_REASON : available ? undefined : lockTitle}
                          className="mt-1 size-4 shrink-0 accent-purple disabled:opacity-40"
                        />
                        <span
                          className="size-11 shrink-0 overflow-hidden rounded-lg border border-line bg-bg"
                          style={{
                            background: `radial-gradient(100% 100% at 50% 0%, ${candidate.rarityColor}2c, var(--color-hero-to) 72%)`,
                          }}
                        >
                          <ItemImage
                            image={candidate.image}
                            alt={displayName}
                            className="size-full p-1"
                          />
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                            <span className="truncate text-xs font-semibold text-text" title={displayName}>
                              {displayName}
                            </span>
                            <RarityPill
                              label={candidate.kind === 'stack' ? 'Stack' : 'Instance'}
                              color={candidate.rarityColor}
                              className="px-1.5 py-0 text-micro"
                            />
                            {intakeStatus && (
                              <span className="hidden sm:inline-flex">
                                <IntakeStateBadge state={intakeStatus.intake_state} scope="SKU" />
                              </span>
                            )}
                            {!tradable && (
                              <Badge tone="neutral" title={NON_TRADABLE_REASON}>
                                {NOT_TRADABLE_LABEL}
                              </Badge>
                            )}
                            {listed && <Badge tone="warn">Listed</Badge>}
                            {!listed && lockLabel && (
                              <Badge
                                tone={available ? 'outline' : 'warn'}
                                title={lockTitle}
                                aria-label={lockTitle}
                              >
                                {lockLabel}
                              </Badge>
                            )}
                          </div>
                          <p className="mt-0.5 truncate text-micro text-text3">
                            {candidate.variantLine} · {formatUsd(candidate.unitValueCents)} FVM
                          </p>
                        </div>
                        <div className="shrink-0 text-right">
                          {selected && candidate.kind === 'stack' ? (
                            <div className="w-[148px]">
                              <QuantityStepper
                                value={Math.min(candidate.available, Math.max(1, qty))}
                                min={1}
                                max={candidate.available}
                                onChange={(value) => setStackQty(candidate, value)}
                                label={`Sell quantity for ${displayName}`}
                                disabled={submitting || !tradable}
                                showSlider={candidate.available > 5}
                                presets={[1, 5, 10].filter(
                                  (preset) =>
                                    preset < candidate.available && preset !== qty,
                                )}
                              />
                              <p className="num mt-1 text-right text-micro text-text3">
                                Sell {qty} of {candidate.available}
                              </p>
                            </div>
                          ) : (
                            <span className="num text-micro text-text3">
                              {candidate.kind === 'stack'
                                ? `${formatQty(candidate.available)} in stack`
                                : 'Unique ×1'}
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                  )
                })}
              </div>
            </div>
          )}
    </>
  )
}
