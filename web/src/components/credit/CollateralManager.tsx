import { useMemo, useState } from 'react'
import { ArrowDownToLine, ArrowUpFromLine, Lock } from 'lucide-react'

import type {
  CreditCollateralItemView,
  CreditCollateralPreview,
  CreditSummaryView,
  InventoryItem,
} from '../../api/types'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import {
  useCreditCollateralAdd,
  useCreditCollateralRemove,
  useCreditPreview,
} from '../../hooks/creditQueries'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import {
  collateralRequestFromItems,
  collateralRequestFromPledged,
  eligibleCollateralItems,
  formatLtvPercent,
} from '../../lib/credit'
import { formatRateBps, formatUsd } from '../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import { itemDisplayName } from '../../lib/skuDisplay'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { NON_TRADABLE_REASON, countNonTradableItems } from '../../lib/tradability'
import { Badge } from '../ui/Badge'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { Button } from '../ui/Button'
import { useToast } from '../ui/ToastContext'
import { CreditErrorNotice } from './CreditErrorNotice'

type CollateralMode = 'add' | 'remove'

export function CollateralManager({
  summary,
  inventoryItems,
  worldTimeMs = 0,
}: {
  summary: CreditSummaryView
  inventoryItems: InventoryItem[]
  worldTimeMs?: number
}) {
  const toast = useToast()
  const previewMutation = useCreditPreview()
  const addMutation = useCreditCollateralAdd()
  const removeMutation = useCreditCollateralRemove()
  const [mode, setMode] = useState<CollateralMode>('add')
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const [actionError, setActionError] = useState<unknown>(null)
  const graceActive = Boolean(summary.loan?.grace_active)
  const collateralSkus = useMemo(
    () => summary.collateral.map((item) => item.sku),
    [summary.collateral],
  )
  const collateralNames = useCatalogNames(collateralSkus)
  useResetOnChange(mode, () => {
    setSelectedIds([])
    setActionError(null)
  })

  const pledgedIds = useMemo(
    () => summary.collateral.map((item) => item.id),
    [summary.collateral],
  )
  const eligible = useMemo(
    () =>
      eligibleCollateralItems(inventoryItems, pledgedIds, worldTimeMs).sort(
        (a, b) => b.value_cents - a.value_cents,
      ),
    [inventoryItems, pledgedIds, worldTimeMs],
  )
  const selectedAddItems = useMemo(
    () => eligible.filter((item) => selectedIds.includes(item.id)),
    [eligible, selectedIds],
  )
  const selectedRemoveItems = useMemo(
    () => summary.collateral.filter((item) => selectedIds.includes(item.id)),
    [summary.collateral, selectedIds],
  )
  const hiddenNonTradable = useMemo(
    () => countNonTradableItems(inventoryItems),
    [inventoryItems],
  )
  const selectionKey = selectedIds.join(',')

  const previewKey =
    selectionKey === '' ? null : `${mode}:${selectionKey}`
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<CreditCollateralPreview>(previewKey, () => {
    if (selectedIds.length === 0) {
      return Promise.resolve(null as unknown as CreditCollateralPreview)
    }
    const request =
      mode === 'add'
        ? collateralRequestFromItems(selectedAddItems)
        : collateralRequestFromPledged(selectedRemoveItems)
    return new Promise<CreditCollateralPreview>((resolve, reject) => {
      previewMutation.mutate(
        {
          action: mode === 'add' ? 'collateral_add' : 'collateral_remove',
          instance_ids: request.instance_ids,
          stacks: request.stacks,
        },
        {
          onSuccess: (data) => resolve(data.preview as CreditCollateralPreview),
          onError: (err) => reject(err),
        },
      )
    })
  })
  const error = actionError ?? previewError

  const toggle = (id: string) => {
    setSelectedIds((current) =>
      current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
    )
    setActionError(null)
  }

  const confirm = () => {
    const items = mode === 'add' ? selectedAddItems : selectedRemoveItems
    if (items.length === 0) {
      return
    }
    const request =
      mode === 'add'
        ? collateralRequestFromItems(selectedAddItems)
        : collateralRequestFromPledged(selectedRemoveItems)
    const mutation = mode === 'add' ? addMutation : removeMutation
    mutation.mutate(
      { instance_ids: request.instance_ids, stacks: request.stacks },
      {
        onSuccess: (data) => {
          toast.success(
            mode === 'add'
              ? `Collateral added. Collateral value is now ${formatUsd(data.collateral.collateral_value_cents)}.`
              : `Collateral released. Collateral value is now ${formatUsd(data.collateral.collateral_value_cents)}.`,
            'Collateral updated',
          )
          setSelectedIds([])
          setActionError(null)
        },
        onError: (err) => setActionError(err),
      },
    )
  }

  const pending = addMutation.isPending || removeMutation.isPending
  const selectedCount = selectedIds.length

  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Collateral</h2>
          <p className="text-micro text-text3">
            Pledged {formatUsd(summary.collateral_value_cents)} value (
            {formatUsd(summary.collateral_market_value_cents)} FVM) · LTV{' '}
            {formatLtvPercent(summary.ltv_bps)}
          </p>
        </div>
        <div className="inline-flex items-center gap-1" role="group" aria-label="Collateral action">
          <Button
            variant={mode === 'add' ? 'active' : 'secondary'}
            size="xs"
            aria-pressed={mode === 'add'}
            onClick={() => setMode('add')}
            leftIcon={<ArrowUpFromLine className="size-3" aria-hidden />}
          >
            Add
          </Button>
          <Button
            variant={mode === 'remove' ? 'active' : 'secondary'}
            size="xs"
            aria-pressed={mode === 'remove'}
            onClick={() => setMode('remove')}
            leftIcon={<ArrowDownToLine className="size-3" aria-hidden />}
          >
            Remove
          </Button>
        </div>
      </header>
      <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_300px]">
        <div className="min-w-0 space-y-3">
          <div>
            <h3 className="mb-1.5 text-micro tracking-wide text-text3 uppercase">
              Current collateral ({summary.collateral.length})
            </h3>
            {summary.collateral.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
                No pledged collateral.
              </p>
            ) : (
              <Table wrapperClassName="overflow-hidden rounded-card border border-line" compact>
                <THead>
                  <TR>
                    {mode === 'remove' && <TH className="w-8 px-2 py-1.5" />}
                    <TH className="px-2 py-1.5 font-medium">Item</TH>
                    <TH className="px-2 py-1.5 text-right font-medium">FVM</TH>
                    <TH className="px-2 py-1.5 text-right font-medium">Haircut</TH>
                    <TH className="px-2 py-1.5 text-right font-medium">Collateral value</TH>
                  </TR>
                </THead>
                <TBody>
                  {summary.collateral.map((item) => (
                    <CollateralRow
                      key={`${item.kind}:${item.id}`}
                      item={item}
                      names={collateralNames}
                      selectable={mode === 'remove'}
                      checked={selectedIds.includes(item.id)}
                      disabled={graceActive}
                      onToggle={() => toggle(item.id)}
                    />
                  ))}
                </TBody>
              </Table>
            )}
            {mode === 'remove' && graceActive && (
              <p className="mt-1.5 flex items-center gap-1.5 text-micro text-warn">
                <Lock className="size-3.5" aria-hidden /> Collateral removal is blocked while a
                margin-call grace period is active. Repay or add collateral to cure LTV first.
              </p>
            )}
          </div>

          {mode === 'add' && (
            <div>
              <h3 className="mb-1.5 text-micro tracking-wide text-text3 uppercase">
                Eligible inventory ({eligible.length})
              </h3>
              {hiddenNonTradable > 0 && (
                <p
                  role="note"
                  className="mb-2 rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[11px] leading-relaxed text-text3"
                  title={NON_TRADABLE_REASON}
                >
                  {hiddenNonTradable} non-tradable item{hiddenNonTradable === 1 ? '' : 's'} excluded
                  from new collateral — keys, collectibles and souvenir-only stickers cannot be pledged.
                </p>
              )}
              {eligible.length === 0 ? (
                <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
                  No free inventory items available to add. Items already pledged, listed or locked on Vault/Trade are excluded.
                </p>
              ) : (
                <ul className="max-h-[280px] space-y-1.5 overflow-y-auto pr-1">
                  {eligible.map((item) => {
                    const checked = selectedIds.includes(item.id)
                    return (
                      <li key={item.id}>
                        <label
                          className={cn(
                            'flex cursor-pointer items-center gap-2.5 rounded-lg border px-2.5 py-1.5 transition-colors',
                            checked
                              ? 'border-lavender-dim/40 bg-lavender-dim/[0.06]'
                              : 'border-line bg-bg/35 hover:border-line-strong',
                          )}
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={() => toggle(item.id)}
                            className="size-4 accent-lavender-dim"
                            aria-label={`Add ${itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })} to collateral`}
                          />
                          <div className="min-w-0 flex-1">
                            <p
                              className="truncate text-xs font-medium text-text"
                              title={itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })}
                            >
                              {itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })}
                              {item.qty > 1 ? ` ×${item.qty}` : ''}
                            </p>
                            <p className="num text-micro text-text3">
                              {item.category_name}
                              {lockShortLabel(item, worldTimeMs) ? (
                                <span
                                  className="ml-1.5 inline-flex rounded-chip border border-line px-1.5 py-0 font-semibold text-text2"
                                  title={lockAriaLabel(item, worldTimeMs) ?? undefined}
                                >
                                  {lockShortLabel(item, worldTimeMs)}
                                </span>
                              ) : null}
                            </p>
                          </div>
                          <span className="num text-xs font-semibold text-text">
                            {formatUsd(item.value_cents)}
                          </span>
                        </label>
                      </li>
                    )
                  })}
                </ul>
              )}
            </div>
          )}
        </div>

        <div className="space-y-3 rounded-card border border-line bg-bg/40 p-3">
          <p className="font-display text-xs font-semibold text-text">
            {mode === 'add' ? 'Add collateral preview' : 'Remove collateral preview'}
          </p>
          {selectedCount === 0 ? (
            <p className="text-micro leading-relaxed text-text3">
              {mode === 'add'
                ? 'Select free inventory items to see the updated LTV and collateral value before confirming.'
                : 'Select pledged items to preview the resulting LTV. Removal is rejected if it pushes LTV above the limit.'}
            </p>
          ) : (
            <dl className="space-y-1.5 text-xs">
              <Row label="Selected items" value={String(selectedCount)} />
              <Row
                label="Collateral value after"
                value={preview ? formatUsd(preview.collateral_value_cents) : '…'}
              />
              <Row
                label="Collateral FVM after"
                value={preview ? formatUsd(preview.collateral_market_value_cents) : '…'}
              />
              <Row
                label="LTV after"
                value={preview ? formatLtvPercent(preview.ltv_bps) : '…'}
                bold
              />
              {preview && (
                <>
                  <Row
                    label="Credit limit after"
                    value={formatUsd(preview.summary.credit_limit_cents)}
                  />
                  <Row
                    label="Max LTV"
                    value={formatLtvPercent(preview.summary.rates.effective_max_ltv_bps)}
                  />
                </>
              )}
            </dl>
          )}
          {preview && (
            <div className="flex flex-wrap gap-1.5">
              <Badge tone="lavender">
                new limit {formatUsd(preview.summary.credit_limit_cents)}
              </Badge>
              <Badge tone="neutral">LTV checked by server</Badge>
            </div>
          )}
          <CreditErrorNotice error={error} />
          <Button
            variant={mode === 'add' ? 'primary' : 'secondary'}
            fullWidth
            onClick={confirm}
            disabled={selectedCount === 0 || !preview || pending}
            loading={pending}
          >
            {mode === 'add'
              ? `Add ${selectedCount || ''} item${selectedCount === 1 ? '' : 's'} as collateral`
              : `Release ${selectedCount || ''} item${selectedCount === 1 ? '' : 's'}`}
          </Button>
          {preview == null && selectedCount > 0 && previewLoading && (
            <p className="text-center text-micro text-text3">Checking LTV with server…</p>
          )}
          {preview == null && selectedCount > 0 && !previewLoading && error == null && (
            <p className="text-center text-micro text-text3">
              Preview unavailable — adjust the selection.
            </p>
          )}
        </div>
      </div>
    </section>
  )
}

function CollateralRow({
  item,
  names,
  selectable,
  checked,
  disabled,
  onToggle,
}: {
  item: CreditCollateralItemView
  names?: SkuNameSource
  selectable: boolean
  checked: boolean
  disabled: boolean
  onToggle: () => void
}) {
  const displayName = resolveSkuName(item.sku, names)
  return (
    <TR className={cn(checked && 'bg-lavender-dim/[0.05]')}>
      {selectable && (
        <TD className="px-2 py-1.5">
          <input
            type="checkbox"
            checked={checked}
            disabled={disabled}
            onChange={onToggle}
            className="size-4 accent-lavender-dim disabled:opacity-40"
            aria-label={`Release ${displayName}`}
          />
        </TD>
      )}
      <TD className="px-2 py-1.5">
        <p className="max-w-[220px] truncate font-medium text-text" title={`${displayName} · ${item.sku}`}>
          {displayName}
        </p>
        <p className="text-micro text-text3 capitalize">
          {item.kind} · qty {item.qty}
        </p>
      </TD>
      <TD className="num px-2 py-1.5 text-right">{formatUsd(item.market_value_cents)}</TD>
      <TD className="num px-2 py-1.5 text-right text-text2">
        {formatRateBps(item.haircut_bps)}
      </TD>
      <TD className="num px-2 py-1.5 text-right font-medium text-lavender">
        {formatUsd(item.collateral_value_cents)}
      </TD>
    </TR>
  )
}

function Row({ label, value, bold = false }: { label: string; value: string; bold?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-text3">{label}</dt>
      <dd className={cn('num', bold ? 'font-semibold text-text' : 'text-text2')}>{value}</dd>
    </div>
  )
}
