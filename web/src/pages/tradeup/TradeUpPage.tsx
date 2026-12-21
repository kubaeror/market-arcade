import { useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { AlertTriangle, ArrowLeft, ShieldAlert, Sparkles } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { tradeupsApi } from '../../api/endpoints'
import type {
  InventoryItem,
  TradeUpPreviewResponse,
  TradeUpResultResponse,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { RARITY_OPTIONS } from '../../lib/catalogFacets'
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
import { TradeUpPreviewSummary } from '../../components/tradeup/TradeUpPreviewSummary'
import { TradeUpRevealModal } from '../../components/tradeup/TradeUpRevealModal'
import { TradeUpSlots } from '../../components/tradeup/TradeUpSlots'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
import { InlineError } from '../../components/ui/States'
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
  }, [allItems, selectedIds]);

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
        <Link to="/inventory" className="inline-flex items-center gap-1 text-text2 hover:text-gold">
          <ArrowLeft className="size-3.5" aria-hidden /> Inventory
        </Link>
        <span aria-hidden>·</span>
        <span className="text-text2">Trade-Up Contract</span>
      </nav>

      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="flex items-center gap-2 font-display text-2xl font-bold tracking-tight text-text">
              <Sparkles className="size-6 text-gold" aria-hidden /> Trade-Up Contract
            </h1>
            <span className="rounded-full border border-gold/30 bg-gold/10 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-gold uppercase">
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
          <section className="panel-surface p-3.5">
            <header className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="font-display text-sm font-semibold tracking-tight text-text">
                  Contract slots · {selectedItems.length} / {requiredSlots}
                </h2>
                <p className="mt-0.5 text-[11px] text-text3">
                  {selectedItems.length === 0
                    ? mode === 'covert'
                      ? `Pick ${requiredSlots} Covert skins — all same rarity and same StatTrak status.`
                      : `Pick ${requiredSlots} same-rarity skins — no Souvenir, Contraband or mixed StatTrak.`
                    : selectedItems.length < requiredSlots
                      ? `Add ${requiredSlots - selectedItems.length} more input${requiredSlots - selectedItems.length === 1 ? '' : 's'} to unlock preview.`
                      : previewError
                        ? 'Contract rejected by server validation — review the reason below.'
                        : 'Contract is full. Server preview is computed below.'}
                </p>
              </div>
              <div className="flex items-center gap-2">
                {selectedRarity && (
                  <Badge tone="gold">
                    {RARITY_OPTIONS.find((option) => option.value === selectedRarity)?.label ??
                      selectedRarity}
                    {selectedStatTrak != null ? (selectedStatTrak ? ' · StatTrak' : ' · Normal') : ''}
                  </Badge>
                )}
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={clearSelection}
                  disabled={selectedItems.length === 0 || submitting}
                >
                  Clear selection
                </Button>
              </div>
            </header>

            <TradeUpSlots
              slotCount={requiredSlots}
              selected={selectedItems}
              onRemove={removeCandidate}
              disabled={submitting}
            />

            {previewError != null && (
              <div className="mt-3 space-y-2">
                <InlineError
                  error={previewError}
                  onRetry={() => {
                    setPreview(null)
                    setPreviewNonce((value) => value + 1)
                  }}
                />
                {isApiError(previewError) && (
                  <p className="text-[11px] text-text3">
                    Server code <code className="num text-text2">{previewError.code}</code> — remove or
                    replace conflicting inputs until the preview succeeds.
                  </p>
                )}
              </div>
            )}

            {executeError != null && (
              <p
                role="alert"
                className="mt-3 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
              >
                {isApiError(executeError)
                  ? `${executeError.code}: ${executeError.message}`
                  : errorMessage(executeError)}
              </p>
            )}

            <p className="mt-3 flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.04] p-2.5 text-[11px] text-warn">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
              Trade-Up is irreversible: signed inputs are permanently consumed, output float is mapped
              from normalized input floats and the new instance receives a reward lock. There are no
              refunds.
            </p>
          </section>

          <section className="panel-surface p-3.5 xl:hidden">
            <h2 className="mb-3 font-display text-sm font-semibold text-text">Preview &amp; outcomes</h2>
            <TradeUpPreviewSummary preview={previewFresh ? preview : null} loading={previewLoading} />
          </section>
        </div>

        <aside className="min-w-0 space-y-4 xl:sticky xl:top-[120px]">
          <section className="panel-surface p-3.5">
            <header className="mb-3 flex items-center justify-between gap-2">
              <div>
                <h2 className="font-display text-sm font-semibold tracking-tight text-text">
                  Server preview
                </h2>
                <p className="mt-0.5 text-[10px] text-text3">
                  {previewFresh
                    ? `Rarity ${preview?.rarity.replace(/_/g, ' ')} → ${preview?.output_rarity.replace(/_/g, ' ')}`
                    : 'Preview appears once all slots are filled'}
                </p>
              </div>
              {previewFresh && previewError == null && (
                <Badge tone="profit">Preview fresh</Badge>
              )}
            </header>

            <div className="hidden xl:block">
              <TradeUpPreviewSummary preview={previewFresh ? preview : null} loading={previewLoading} />
            </div>

            <div className="mt-3 space-y-2 border-t border-line pt-3">
              {!previewFresh && selectedItems.length === requiredSlots && previewLoading && (
                <p className="text-[11px] text-text3">Computing server preview…</p>
              )}
              {selectionComplete && previewError == null && !previewFresh && !previewLoading && (
                <p className="text-[11px] text-text3">
                  Waiting for deterministic server preview before the contract can be signed.
                </p>
              )}
              {selectedItems.length === requiredSlots &&
                previewError == null &&
                !previewFresh &&
                !previewLoading && (
                  <div className="flex flex-wrap gap-2">
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => {
                        setPreview(null)
                        setPreviewNonce((value) => value + 1)
                      }}
                    >
                      Recompute preview
                    </Button>
                  </div>
                )}
              {selectedItems.length > 0 && selectedItems.length < requiredSlots && (
                <p className="flex items-center gap-1.5 text-[11px] text-text3">
                  <ShieldAlert className="size-3.5" aria-hidden />
                  {requiredSlots - selectedItems.length} slot
                  {requiredSlots - selectedItems.length === 1 ? '' : 's'} still empty.
                </p>
              )}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="num text-[11px] text-text3">
                  {previewFresh && preview ? (
                    <>
                      Expected EV{' '}
                      <span className="font-semibold text-gold">
                        {formatUsd(preview.ev_cents)}
                      </span>{' '}
                      · collection shares sum to 100%
                    </>
                  ) : (
                    'Sign is enabled only with a fresh server preview.'
                  )}
                </span>
                <Button
                  variant="primary"
                  size="md"
                  disabled={
                    !previewFresh ||
                    previewLoading ||
                    previewError != null ||
                    !selectionComplete ||
                    submitting
                  }
                  onClick={() => setConfirmOpen(true)}
                  leftIcon={<Sparkles className="size-4" />}
                >
                  Sign contract
                </Button>
              </div>
            </div>
          </section>
        </aside>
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
                <p className="num mt-0.5 font-semibold text-gold">{formatUsd(preview.ev_cents)}</p>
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