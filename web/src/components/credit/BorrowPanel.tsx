import { useMemo, useState } from 'react'
import { Coins, Info, PackageOpen, ShieldCheck } from 'lucide-react'

import type {
  CreditBorrowPreview,
  CreditSummaryView,
  InventoryItem,
} from '../../api/types'
import { useCreditBorrow, useCreditPreview } from '../../hooks/creditQueries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { cn } from '../../lib/cn'
import {
  collateralRequestFromItems,
  creditErrorGuidance,
  eligibleCollateralItems,
  formatLtvPercent,
} from '../../lib/credit'
import { formatRateBps, formatUsd, parseUsdToCents } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { readableAccentText } from '../ui/badgeUtils'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { EmptyState } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { CreditErrorNotice } from './CreditErrorNotice'

export function BorrowPanel({
  summary,
  inventoryItems,
  inventoryLoading,
}: {
  summary: CreditSummaryView
  inventoryItems: InventoryItem[]
  inventoryLoading: boolean
}) {
  const toast = useToast()
  const previewMutation = useCreditPreview()
  const borrowMutation = useCreditBorrow()
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const [amountInput, setAmountInput] = useState('')
  const [borrowError, setBorrowError] = useState<unknown>(null)
  const debouncedAmount = useDebouncedValue(amountInput, 260)

  const pledgedIds = useMemo(
    () => summary.collateral.map((item) => item.id),
    [summary.collateral],
  )
  const eligible = useMemo(
    () =>
      eligibleCollateralItems(inventoryItems, pledgedIds).sort(
        (a, b) => b.value_cents - a.value_cents,
      ),
    [inventoryItems, pledgedIds],
  )
  const selectedItems = useMemo(
    () => eligible.filter((item) => selectedIds.includes(item.id)),
    [eligible, selectedIds],
  )
  const parsedAmount = parseUsdToCents(debouncedAmount)
  const hasAmount = parsedAmount != null && parsedAmount > 0
  // The server requires a positive principal for borrow previews, and v1 has no
  // read endpoint for hypothetical collateral aggregates (credit summary/limit
  // only cover already-pledged collateral). When the amount is empty we probe
  // with 1¢ to read server-computed collateral value / max borrow / limit (which
  // depend solely on the selected collateral and house budget) and hide all fee
  // and principal rows until a real amount is entered.
  const previewPrincipal = hasAmount ? parsedAmount : 1

  const previewKey = useMemo(() => {
    if (selectedItems.length === 0) {
      return null
    }
    const request = collateralRequestFromItems(selectedItems)
    return JSON.stringify({
      principal: previewPrincipal,
      instance_ids: request.instance_ids,
      stacks: request.stacks,
    })
  }, [selectedItems, previewPrincipal])
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<CreditBorrowPreview>(previewKey, () => {
    if (selectedItems.length === 0) {
      return Promise.resolve(null as unknown as CreditBorrowPreview)
    }
    const request = collateralRequestFromItems(selectedItems)
    return new Promise<CreditBorrowPreview>((resolve, reject) => {
      previewMutation.mutate(
        {
          action: 'borrow',
          principal_cents: previewPrincipal,
          instance_ids: request.instance_ids,
          stacks: request.stacks,
        },
        {
          onSuccess: (data) => resolve(data.preview as CreditBorrowPreview),
          onError: (err) => reject(err),
        },
      )
    })
  })
  const error = borrowError ?? previewError

  const toggleItem = (id: string) => {
    setSelectedIds((current) =>
      current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
    )
    setBorrowError(null)
  }

  const amountValid = amountInput.trim() !== '' && parsedAmount != null
  const exceedsMax =
    preview != null && amountValid && parsedAmount != null && parsedAmount > preview.max_borrow_cents
  const canConfirm =
    amountValid &&
    preview != null &&
    preview.executable &&
    preview.principal_cents === parsedAmount &&
    parsedAmount != null &&
    parsedAmount > 0 &&
    parsedAmount <= preview.max_borrow_cents &&
    !borrowMutation.isPending

  const confirmBorrow = () => {
    if (!canConfirm || parsedAmount == null) {
      return
    }
    const request = collateralRequestFromItems(selectedItems)
    borrowMutation.mutate(
      {
        principal_cents: parsedAmount,
        instance_ids: request.instance_ids,
        stacks: request.stacks,
      },
      {
        onSuccess: (data) => {
          toast.success(
            `Borrowed ${formatUsd(data.borrowed.net_disbursement_cents)} net to Vault Balance (principal ${formatUsd(data.borrowed.principal_cents)}, fee ${formatUsd(data.borrowed.origination_fee_cents)}).`,
            'Credit disbursed',
          )
          setSelectedIds([])
          setAmountInput('')
          setBorrowError(null)
        },
        onError: (err) => setBorrowError(err),
      },
    )
  }

  return (
    <div className="grid gap-4 xl:grid-cols-[minmax(0,1.1fr)_minmax(0,0.9fr)] xl:items-start">
      <section className="panel-surface overflow-hidden">
        <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender">
              <Coins className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Choose collateral</h2>
              <p className="text-[11px] text-text3">
                Unlocked, unlisted inventory · item FVM is valued server-side with category haircuts
              </p>
            </div>
          </div>
          {selectedIds.length > 0 && (
            <Button variant="ghost" size="xs" onClick={() => setSelectedIds([])}>
              Clear ({selectedIds.length})
            </Button>
          )}
        </header>
        <div className="max-h-[560px] overflow-y-auto p-3">
          {inventoryLoading ? (
            <div className="space-y-2">
              {Array.from({ length: 4 }).map((_, index) => (
                <div key={index} className="h-14 animate-pulse rounded-card bg-white/5" />
              ))}
            </div>
          ) : eligible.length === 0 ? (
            <EmptyState
              icon={<PackageOpen className="size-5" />}
              title="No eligible collateral"
              description="Inventory items must be owned, unlocked, not listed and not escrowed. Buy or unlock items on the Market, VAULT730 or container bay, then return here to borrow against them."
            />
          ) : (
            <ul className="space-y-1.5">
              {eligible.map((item) => {
                const checked = selectedIds.includes(item.id)
                return (
                  <li key={item.id}>
                    <label
                      className={cn(
                        'flex cursor-pointer items-center gap-3 rounded-card border px-2.5 py-2 transition-colors',
                        checked
                          ? 'border-lavender/40 bg-lavender/[0.07]'
                          : 'border-line bg-bg/35 hover:border-line-strong',
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => toggleItem(item.id)}
                        className="size-4 shrink-0 accent-lavender"
                        aria-label={`Select ${item.name} as collateral`}
                      />
                      <ItemImage
                        image={item.image}
                        alt={item.name}
                        className="size-9 shrink-0 rounded-lg border border-line/70 bg-bg/50"
                      />
                      <div className="min-w-0 flex-1">
                        <p className="truncate font-display text-xs font-semibold text-text">
                          {item.name}
                          {item.qty > 1 ? ` ×${item.qty}` : ''}
                        </p>
                        <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                          <span
                            className="inline-flex items-center gap-1 rounded-full px-1.5 py-0.5"
                            style={{
                              color: readableAccentText(item.rarity_color),
                              backgroundColor: `${item.rarity_color}18`,
                            }}
                          >
                            {item.rarity_name}
                          </span>
                          <span>{item.category_name}</span>
                          <span className="num">
                            {item.kind === 'stack' ? `stack ×${item.qty}` : 'unique instance'}
                          </span>
                        </div>
                      </div>
                      <div className="shrink-0 text-right">
                        <p className="text-[9px] tracking-wide text-text3 uppercase">FVM</p>
                        <p className="num text-xs font-semibold text-text">{formatUsd(item.value_cents)}</p>
                        <p className="text-[9px] text-text3">haircut on preview</p>
                      </div>
                    </label>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </section>

      <div className="space-y-3 xl:sticky xl:top-24">
        <section className="panel-surface overflow-hidden">
          <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Borrow</h2>
              <p className="text-[11px] text-text3">One active loan per profile · settled in Vault Balance</p>
            </div>
            <Badge tone="lavender" mono>
              Vault {formatUsd(summary.balance_vault_cents)}
            </Badge>
          </header>
          <div className="space-y-3.5 p-4">
            <div className="rounded-card border border-line bg-bg/40 p-3 text-[11px] leading-relaxed text-text2">
              <p className="flex items-center gap-1.5 font-display text-[11px] font-semibold text-text">
                <ShieldCheck className="size-3.5 text-lavender-dim" aria-hidden /> How Lombard credit works
              </p>
              <p className="mt-1 text-text3">
                Pledge unlocked inventory and borrow Vault Balance up to{' '}
                {formatLtvPercent(summary.rates.effective_max_ltv_bps)} of its haircut collateral
                value. Pledged items stay yours and count in net worth, but cannot be sold, listed
                or moved until released. Interest accrues daily; a margin call begins at{' '}
                {formatLtvPercent(summary.rates.margin_call_ltv_bps)} LTV and forced liquidation at{' '}
                {formatLtvPercent(summary.rates.liquidation_ltv_bps)}.
              </p>
            </div>

            <label className="block">
              <span className="mb-1.5 flex items-center justify-between text-xs font-medium text-text2">
                <span>Borrow amount (USD)</span>
                {preview && (
                  <span className="text-[10px] text-text3">
                    Max {formatUsd(preview.max_borrow_cents)}
                  </span>
                )}
              </span>
              <div className="flex items-center rounded-control border border-line bg-bg/70 focus-within:border-lavender/50">
                <span className="num pl-3 text-sm text-text3">$</span>
                <input
                  type="text"
                  inputMode="decimal"
                  value={amountInput}
                  onChange={(event) => {
                    setAmountInput(event.target.value)
                    setBorrowError(null)
                  }}
                  placeholder={preview ? (preview.max_borrow_cents / 100).toFixed(2) : '0.00'}
                  className="num h-10 w-full bg-transparent px-2 text-sm text-text outline-none placeholder:text-text3"
                />
                {preview && preview.max_borrow_cents > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      setAmountInput((preview.max_borrow_cents / 100).toFixed(2))
                      setBorrowError(null)
                    }}
                    className="pr-3 text-[10px] font-semibold text-lavender uppercase hover:text-text"
                  >
                    Max
                  </button>
                )}
              </div>
              {debouncedAmount.trim() !== '' && parsedAmount == null && (
                <p className="mt-1 text-[11px] text-warn">Enter a positive USD amount with up to 2 decimals.</p>
              )}
              {exceedsMax && preview && (
                <p className="mt-1 text-[11px] text-warn">
                  Amount exceeds the server-computed max borrow of {formatUsd(preview.max_borrow_cents)}.
                </p>
              )}
            </label>

            {selectedIds.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                Select eligible inventory items to see your collateral value, LTV limit and borrow
                preview. No more than {formatLtvPercent(summary.rates.effective_max_ltv_bps)} of
                collateral value can be borrowed.
              </p>
            ) : (
              <div className="space-y-2 rounded-card border border-line bg-bg/45 p-3 text-xs">
                <div className="grid grid-cols-2 gap-x-3 gap-y-2">
                  <BorrowMetric
                    label="Selected FVM"
                    value={preview ? formatUsd(preview.collateral_market_value_cents) : '…'}
                  />
                  <BorrowMetric
                    label="Collateral value"
                    value={preview ? formatUsd(preview.collateral_value_cents) : '…'}
                  />
                  <BorrowMetric
                    label={`Max LTV ${formatLtvPercent(preview?.max_ltv_bps ?? summary.rates.effective_max_ltv_bps)}`}
                    value={preview ? formatUsd(preview.credit_limit_cents) : '…'}
                  />
                  <BorrowMetric
                    label="Max borrow"
                    value={preview ? formatUsd(preview.max_borrow_cents) : '…'}
                    tone="lavender"
                  />
                </div>
                {preview && (
                  <>
                    <div className="h-px bg-line" />
                    {hasAmount ? (
                      <>
                        <dl className="space-y-1.5">
                          <BorrowRow label="Principal" value={formatUsd(preview.principal_cents)} />
                          <BorrowRow label="Origination fee" value={formatUsd(preview.origination_fee_cents)} />
                          <BorrowRow
                            label="Net disbursement to Vault"
                            value={formatUsd(preview.net_disbursement_cents)}
                            bold
                          />
                          <BorrowRow
                            label="Daily interest rate"
                            value={`${formatRateBps(preview.daily_rate_bps)} / day`}
                          />
                          <BorrowRow label="LTV after" value={formatLtvPercent(preview.ltv_bps)} />
                          <BorrowRow
                            label="Vault Balance after"
                            value={formatUsd(preview.balance_after_cents)}
                          />
                        </dl>
                        <div className="flex flex-wrap items-center gap-1.5 pt-1">
                          {preview.executable ? (
                            <Badge tone="profit">Executable</Badge>
                          ) : (
                            <Badge tone="warn">Not executable</Badge>
                          )}
                          {preview.reason && !preview.executable && (
                            <span className="text-[11px] text-warn">
                              {creditErrorGuidance(preview.reason).guidance}
                            </span>
                          )}
                        </div>
                      </>
                    ) : (
                      <p className="text-[11px] leading-relaxed text-text3">
                        Enter a borrow amount up to{' '}
                        <span className="num text-lavender">
                          {formatUsd(preview.max_borrow_cents)}
                        </span>{' '}
                        to preview origination fee, daily interest, LTV after and net disbursement.
                      </p>
                    )}
                  </>
                )}
                {!preview && previewLoading && (
                  <p className="text-[11px] text-text3">Calculating server preview…</p>
                )}
              </div>
            )}

            <CreditErrorNotice error={error} />

            <Button
              variant="primary"
              fullWidth
              onClick={confirmBorrow}
              disabled={!canConfirm}
              loading={borrowMutation.isPending}
              leftIcon={<Coins className="size-4" aria-hidden />}
            >
              {amountValid && parsedAmount
                ? `Borrow ${formatUsd(parsedAmount)}`
                : 'Preview & borrow'}
            </Button>
            <p className="flex items-start gap-1.5 text-[10px] leading-relaxed text-text3">
              <Info className="mt-0.5 size-3 shrink-0" aria-hidden />
              Origination fee and daily interest reduce your returns; loan proceeds are Vault
              Balance, not external inflow, and the debt subtracts from net worth. Early repayment
              is free of penalty.
            </p>
          </div>
        </section>
      </div>
    </div>
  )
}

function BorrowMetric({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender'
}) {
  return (
    <div className="rounded-lg border border-line/70 bg-bg/40 px-2.5 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-xs font-semibold', tone === 'lavender' ? 'text-lavender' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}

function BorrowRow({ label, value, bold = false }: { label: string; value: string; bold?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-text3">{label}</dt>
      <dd className={cn('num', bold ? 'font-semibold text-text' : 'text-text2')}>{value}</dd>
    </div>
  )
}
