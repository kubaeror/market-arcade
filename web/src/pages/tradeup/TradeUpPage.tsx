import { useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { ArrowLeft, Sparkles } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { tradeupsApi } from '../../api/endpoints'
import type {
  InventoryItem,
  TradeUpPreviewResponse,
  TradeUpResultResponse,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import {
  TRADE_UP_COVERT_INPUTS,
  TRADE_UP_STANDARD_INPUTS,
  candidateMatchesMode,
  isTradeUpEligible,
  statTrakOf,
  tradeUpModeForRarity,
  tradeUpSlotCount,
  type TradeUpMode,
} from '../../lib/inventory'
import { invalidateItemSystems } from '../../lib/invalidation'
import { TradeUpCandidatePanel } from '../../components/tradeup/TradeUpCandidatePanel'
import { TradeUpContractSlotsPanel } from '../../components/tradeup/TradeUpContractSlotsPanel'
import { TradeUpPreviewAside } from '../../components/tradeup/TradeUpPreviewAside'
import { TradeUpPreviewSummary } from '../../components/tradeup/TradeUpPreviewSummary'
import { TradeUpRevealModal } from '../../components/tradeup/TradeUpRevealModal'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
import { Tabs } from '../../components/ui/Tabs'
import { useToast } from '../../components/ui/ToastContext'

function itemKeyOf(item: InventoryItem): string {
  return item.instance_id ?? item.id
}

/**
 * Trade-Up Contract builder: Standard 10-input contracts or Covert 5-input
 * knife/glove contracts. Selection is validated server-side via preview and
 * signed atomically; inputs are consumed with no refunds.
 */
export function TradeUpPage() {
  const [searchParams] = useSearchParams()
  const queryClient = useQueryClient()
  const toast = useToast()

  const inventoryQuery = useInventoryList({ group_by: 'none', kind: 'instance' })
  const allItems = useMemo(() => inventoryQuery.data?.items ?? [], [inventoryQuery.data?.items])

  const [mode, setMode] = useState<TradeUpMode>('standard')
  const [selectedIds, setSelectedIds] = useState<string[]>([])

  const [preview, setPreview] = useState<TradeUpPreviewResponse | null>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [result, setResult] = useState<TradeUpResultResponse | null>(null)
  const [resultOpen, setResultOpen] = useState(false)
  const [previewNonce, setPreviewNonce] = useState(0)

  const requiredSlots = tradeUpSlotCount(mode)
  const pickParam = searchParams.get('pick') ?? ''
  const pickAppliedRef = useRef(false)

  const selectedItems = useMemo(() => {
    const byKey = new Map(allItems.map((item) => [itemKeyOf(item), item]))
    return selectedIds.map((id) => byKey.get(id)).filter((item): item is InventoryItem => item != null)
  }, [allItems, selectedIds])

  const selectedRarity = selectedItems[0]?.rarity ?? ''
  const selectedStatTrak = selectedItems.length > 0 ? statTrakOf(selectedItems[0]) : null

  // Preload a selection handed over from Inventory ("Use in Trade-Up").
  useEffect(() => {
    if (pickAppliedRef.current || !inventoryQuery.data) {
      return
    }
    pickAppliedRef.current = true
    if (!pickParam) {
      return
    }
    const requested = pickParam
      .split(',')
      .map((entry) => entry.trim())
      .filter(Boolean)
    const byKey = new Map(allItems.map((item) => [itemKeyOf(item), item]))
    const matched = requested
      .map((id) => byKey.get(id))
      .filter((item): item is InventoryItem => item != null && isTradeUpEligible(item))
      .filter((item) => tradeUpModeForRarity(item.rarity) != null)
    if (matched.length === 0) {
      return
    }
    const first = matched[0]
    const pickedMode = tradeUpModeForRarity(first.rarity) ?? 'standard'
    const slots = tradeUpSlotCount(pickedMode)
    const firstStattrak = statTrakOf(first)
    const compatible = matched
      .filter(
        (item) =>
          candidateMatchesMode(item, pickedMode) &&
          item.rarity === first.rarity &&
          statTrakOf(item) === firstStattrak,
      )
      .slice(0, slots)
    setMode(pickedMode)
    setSelectedIds(compatible.map(itemKeyOf))
  }, [allItems, inventoryQuery.data, pickParam])

  const eligibleCandidates = useMemo(
    () => allItems.filter((item) => candidateMatchesMode(item, mode)),
    [allItems, mode],
  )

  const selectionSignature = useMemo(() => selectedIds.join(','), [selectedIds])
  const selectionComplete = selectedItems.length === requiredSlots

  useEffect(() => {
    if (!selectionComplete || selectedItems.length === 0) {
      setPreview(null)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    let cancelled = false
    setPreviewLoading(true)
    setPreviewError(null)
    setPreview(null)
    tradeupsApi
      .preview({ instance_ids: selectedIds })
      .then((data) => {
        if (!cancelled) {
          setPreview(data)
          setPreviewLoading(false)
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setPreview(null)
          setPreviewError(error)
          setPreviewLoading(false)
        }
      })
    return () => {
      cancelled = true
    }
    // selectionSignature captures id order/content; requiredSlots captures mode.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectionSignature, selectionComplete, requiredSlots, previewNonce])

  const previewFresh =
    preview != null && preview.instance_ids.join(',') === selectionSignature

  const incompatibleReason = (item: InventoryItem): string | null => {
    if (selectedItems.length === 0) {
      return null
    }
    if (selectedRarity && item.rarity !== selectedRarity) {
      return `All inputs must share the same rarity (${selectedRarity.replace(/_/g, ' ')}).`
    }
    if (selectedStatTrak != null && statTrakOf(item) !== selectedStatTrak) {
      return 'All inputs must be StatTrak or all non-StatTrak.'
    }
    return null
  }

  const changeMode = (next: TradeUpMode) => {
    if (next === mode) {
      return
    }
    setMode(next)
    setSelectedIds([])
    setPreview(null)
    setPreviewError(null)
    setExecuteError(null)
  }

  const addCandidate = (item: InventoryItem) => {
    const key = itemKeyOf(item)
    if (selectedIds.includes(key) || selectedIds.length >= requiredSlots) {
      return
    }
    if (incompatibleReason(item)) {
      return
    }
    setSelectedIds((current) => [...current, key])
    setExecuteError(null)
  }

  const removeCandidate = (index: number) => {
    setSelectedIds((current) => current.filter((_, idx) => idx !== index))
    setExecuteError(null)
  }

  const clearSelection = () => {
    setSelectedIds([])
    setPreview(null)
    setPreviewError(null)
    setExecuteError(null)
  }

  const signContract = async () => {
    if (submitting || !previewFresh) {
      return
    }
    setSubmitting(true)
    setExecuteError(null)
    try {
      const executed = await tradeupsApi.execute({ instance_ids: selectedIds })
      setResult(executed)
      setResultOpen(true)
      setConfirmOpen(false)
      setSelectedIds([])
      setPreview(null)
      toast.success(
        executed.message || `Trade-Up forged ${executed.output_sku}.`,
        'Contract signed',
      )
      invalidateItemSystems(queryClient)
    } catch (error) {
      setConfirmOpen(false)
      setExecuteError(error)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Trade-Up failed',
      )
    } finally {
      setSubmitting(false)
    }
  }

  const modeDefaults =
    mode === 'covert'
      ? `Covert contracts take ${TRADE_UP_COVERT_INPUTS} Covert inputs → 1 knife/glove (StatTrak only rolls knives)`
      : `Standard contracts take ${TRADE_UP_STANDARD_INPUTS} same-rarity inputs → 1 skin one rarity higher`

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-[11px] text-text3">
        <Link to="/inventory" className="inline-flex items-center gap-1 text-text2 hover:text-lavender">
          <ArrowLeft className="size-3.5" aria-hidden /> Inventory
        </Link>
        <span aria-hidden>·</span>
        <span className="text-text2">Trade-Up Contract</span>
      </nav>

      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="flex items-center gap-2 font-display text-2xl font-bold tracking-tight text-text">
              <Sparkles className="size-6 text-lavender" aria-hidden /> Trade-Up Contract
            </h1>
            <span className="rounded-full border border-lavender/30 bg-lavender/10 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-lavender uppercase">
              {mode === 'covert' ? `${TRADE_UP_COVERT_INPUTS} → 1 · knife / glove` : `${TRADE_UP_STANDARD_INPUTS} → 1 · next rarity`}
            </span>
          </div>
          <p className="mt-1 text-xs text-text2">
            Combine unlocked unique skins of one rarity and edition into a deterministic server-rolled
            contract. Preview collection shares, float mapping, outcomes and EV before signing.
          </p>
        </div>

        <div className="space-y-1.5">
          <Tabs
            ariaLabel="Trade-Up contract mode"
            variant="segment"
            size="sm"
            value={mode}
            onChange={(value) => changeMode(value as TradeUpMode)}
            items={[
              {
                id: 'standard',
                label: `Standard · ${TRADE_UP_STANDARD_INPUTS} slots`,
              },
              {
                id: 'covert',
                label: `Covert · ${TRADE_UP_COVERT_INPUTS} slots`,
              },
            ]}
            className="rounded-control border border-line bg-bg/60 p-1"
          />
          <p className="text-right text-[10px] text-text3">{modeDefaults}</p>
        </div>
      </div>

      <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,320px)_minmax(0,1fr)_minmax(0,400px)]">
        <TradeUpCandidatePanel
          key={mode}
          eligibleCandidates={eligibleCandidates}
          selectedIds={selectedIds}
          requiredSlots={requiredSlots}
          mode={mode}
          loading={inventoryQuery.isLoading && !inventoryQuery.data}
          error={inventoryQuery.isError && !inventoryQuery.data ? inventoryQuery.error : null}
          onRetry={() => void inventoryQuery.refetch()}
          incompatibleReason={incompatibleReason}
          onAdd={addCandidate}
          onRemove={removeCandidate}
        />

        <div className="min-w-0 space-y-4">
          <TradeUpContractSlotsPanel
            selectedItems={selectedItems}
            requiredSlots={requiredSlots}
            mode={mode}
            selectedRarity={selectedRarity}
            selectedStatTrak={selectedStatTrak}
            previewError={previewError}
            executeError={executeError}
            submitting={submitting}
            onClearSelection={clearSelection}
            onRemoveCandidate={removeCandidate}
            onRetryPreview={() => {
              setPreview(null)
              setPreviewNonce((value) => value + 1)
            }}
          />

          <section className="panel-surface p-3.5 xl:hidden">
            <h2 className="mb-3 font-display text-sm font-semibold text-text">Preview &amp; outcomes</h2>
            <TradeUpPreviewSummary preview={previewFresh ? preview : null} loading={previewLoading} />
          </section>
        </div>

        <TradeUpPreviewAside
          preview={preview}
          previewFresh={previewFresh}
          previewLoading={previewLoading}
          previewError={previewError}
          selectionComplete={selectionComplete}
          selectedCount={selectedItems.length}
          requiredSlots={requiredSlots}
          submitting={submitting}
          onRecomputePreview={() => {
            setPreview(null)
            setPreviewNonce((value) => value + 1)
          }}
          onSign={() => setConfirmOpen(true)}
        />
      </div>

      <ConfirmDialog
        open={confirmOpen}
        onClose={() => setConfirmOpen(false)}
        onConfirm={() => void signContract()}
        title="Sign Trade-Up contract?"
        description={`${selectedItems.length} input instance${selectedItems.length === 1 ? '' : 's'} will be consumed permanently and replaced by one server-rolled ${preview?.output_rarity.replace(/_/g, ' ') ?? ''} output. This cannot be undone.`}
        confirmLabel="Sign contract"
        variant="primary"
        loading={submitting}
      >
        {previewFresh && preview && (
          <div className="space-y-2 text-xs">
            <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3">
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Expected EV</p>
                <p className="num mt-0.5 font-semibold text-lavender">{formatUsd(preview.ev_cents)}</p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Input cost basis</p>
                <p className="num mt-0.5 text-text2">{formatUsd(preview.input_cost_basis_cents)}</p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Possible outputs</p>
                <p className="num mt-0.5 text-text2">{preview.possible_outputs.length}</p>
              </div>
              <div>
                <p className="text-[10px] tracking-wide text-text3 uppercase">Output lock</p>
                <p className="num mt-0.5 text-warn">Reward lock applied</p>
              </div>
            </div>
            <ul className="max-h-36 space-y-1 overflow-y-auto rounded-card border border-line/70 bg-bg/40 p-2 text-[11px]">
              {selectedItems.map((item) => (
                <li key={itemKeyOf(item)} className="flex items-center justify-between gap-2">
                  <span className="truncate text-text2">{item.name}</span>
                  <span className="num shrink-0 text-text3">{formatFloatMicro(item.float_micro)}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </ConfirmDialog>

      <TradeUpRevealModal
        open={resultOpen && result != null}
        result={result}
        onClose={() => setResultOpen(false)}
      />
    </div>
  )
}