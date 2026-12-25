import { useMemo, useState } from 'react'

import type { CreditBorrowPreview, CreditSummaryView, InventoryItem } from '../../api/types'
import { useCreditBorrow, useCreditPreview } from '../../hooks/creditQueries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { collateralRequestFromItems, eligibleCollateralItems } from '../../lib/credit'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import { countNonTradableItems } from '../../lib/tradability'
import { useToast } from '../ui/ToastContext'
import { BorrowCollateralPanel } from './BorrowCollateralPanel'
import { BorrowPreviewPanel } from './BorrowPreviewPanel'

export function BorrowPanel({
  summary,
  inventoryItems,
  inventoryLoading,
  worldTimeMs = 0,
}: {
  summary: CreditSummaryView
  inventoryItems: InventoryItem[]
  inventoryLoading: boolean
  worldTimeMs?: number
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
      eligibleCollateralItems(inventoryItems, pledgedIds, worldTimeMs).sort(
        (a, b) => b.value_cents - a.value_cents,
      ),
    [inventoryItems, pledgedIds, worldTimeMs],
  )
  const selectedItems = useMemo(
    () => eligible.filter((item) => selectedIds.includes(item.id)),
    [eligible, selectedIds],
  )
  const hiddenNonTradable = useMemo(
    () => countNonTradableItems(inventoryItems),
    [inventoryItems],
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
      <BorrowCollateralPanel
        eligible={eligible}
        inventoryLoading={inventoryLoading}
        selectedIds={selectedIds}
        onToggle={toggleItem}
        onClearSelection={() => setSelectedIds([])}
        excludedNonTradableCount={hiddenNonTradable}
        worldTimeMs={worldTimeMs}
      />
      <BorrowPreviewPanel
        summary={summary}
        selectedCount={selectedIds.length}
        preview={preview}
        previewLoading={previewLoading}
        borrowPending={borrowMutation.isPending}
        amountInput={amountInput}
        onAmountInputChange={(value) => {
          setAmountInput(value)
          setBorrowError(null)
        }}
        debouncedAmount={debouncedAmount}
        parsedAmount={parsedAmount}
        hasAmount={hasAmount}
        exceedsMax={exceedsMax}
        error={error}
        canConfirm={canConfirm}
        onConfirm={confirmBorrow}
      />
    </div>
  )
}
