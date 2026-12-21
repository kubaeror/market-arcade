import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Check, Search } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { wantedApi } from '../../api/endpoints'
import type { MarketItemSummary, WantedCriteria, WantedAdRequest } from '../../api/types'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useMarketItems } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { EDITION_OPTIONS, WEAR_OPTIONS } from '../../lib/catalogFacets'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { prettySkuName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

const DURATION_OPTIONS = [
  { value: '86400000', label: '1 day' },
  { value: '259200000', label: '3 days' },
  { value: '604800000', label: '7 days' },
  { value: '1209600000', label: '14 days' },
  { value: '2592000000', label: '30 days' },
]

function parseFloatMicro(raw: string): number | null | 'invalid' {
  const trimmed = raw.trim()
  if (!trimmed) {
    return null
  }
  if (!/^\d(\.\d{0,6})?$/.test(trimmed)) {
    return 'invalid'
  }
  const value = Number(trimmed)
  if (!Number.isFinite(value) || value < 0 || value > 1) {
    return 'invalid'
  }
  return Math.round(value * 1_000_000)
}

export interface WantedCreateModalProps {
  open: boolean
  onClose: () => void
  vaultBalanceCents: number
}

export function WantedCreateModal({ open, onClose, vaultBalanceCents }: WantedCreateModalProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [targetMode, setTargetMode] = useState<'sku' | 'base'>('sku')
  const [query, setQuery] = useState('')
  const debounced = useDebouncedValue(query.trim(), 250)
  const [selectedSku, setSelectedSku] = useState<MarketItemSummary | null>(null)
  const [selectedBaseId, setSelectedBaseId] = useState<string | null>(null)
  const [selectedBaseName, setSelectedBaseName] = useState<string>('')
  const [wear, setWear] = useState('')
  const [edition, setEdition] = useState('')
  const [floatMin, setFloatMin] = useState('')
  const [floatMax, setFloatMax] = useState('')
  const [patternTier, setPatternTier] = useState('')
  const [minStickers, setMinStickers] = useState('')
  const [requiredSticker, setRequiredSticker] = useState('')
  const [certifiedOnly, setCertifiedOnly] = useState(false)
  const [featuredOnly, setFeaturedOnly] = useState(false)
  const [craftedOnly, setCraftedOnly] = useState(false)
  const [quantity, setQuantity] = useState(1)
  const [priceInput, setPriceInput] = useState('')
  const [partialFill, setPartialFill] = useState(true)
  const [durationMs, setDurationMs] = useState(String(DURATION_OPTIONS[0].value))
  const [title, setTitle] = useState('')
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [touched, setTouched] = useState(false)

  const searchQuery = useMarketItems(
    { search: debounced, per_page: 16, page: 1, sort: 'top_volume' },
    open && debounced.length >= 2,
  )
  const results = useMemo(() => searchQuery.data?.items ?? [], [searchQuery.data?.items])
  const baseOptions = useMemo(() => {
    const map = new Map<string, MarketItemSummary>()
    for (const item of results) {
      if (!map.has(item.base_id)) {
        map.set(item.base_id, item)
      }
    }
    return [...map.values()]
  }, [results])

  const priceCents = parseUsdToCents(priceInput)
  const floatMinMicro = parseFloatMicro(floatMin)
  const floatMaxMicro = parseFloatMicro(floatMax)
  const floatError =
    floatMinMicro === 'invalid' || floatMaxMicro === 'invalid'
      ? 'Float must be between 0 and 1 with up to 6 decimals.'
      : typeof floatMinMicro === 'number' && typeof floatMaxMicro === 'number' && floatMinMicro > floatMaxMicro
        ? 'Minimum float cannot exceed maximum float.'
        : null
  const minStickersParsed = minStickers.trim() === '' ? null : Number(minStickers)
  const minStickersError =
    minStickersParsed != null && (!Number.isInteger(minStickersParsed) || minStickersParsed < 0 || minStickersParsed > 5)
      ? 'Min stickers must be a whole number between 0 and 5.'
      : null
  const escrowCents = priceCents != null ? priceCents * quantity : 0
  const escrowShortfall = escrowCents > vaultBalanceCents
  const criteriaError =
    targetMode === 'sku' ? (!selectedSku ? 'Select a SKU first.' : null) : !selectedBaseId ? 'Select a base item first.' : null
  const priceError = priceInput.trim() === '' ? 'Enter a price per unit.' : priceCents == null ? 'Enter a price like 12.50.' : null
  const canSubmit =
    !criteriaError && !priceError && !floatError && !minStickersError && !escrowShortfall && quantity > 0

  const reset = () => {
    setTargetMode('sku')
    setQuery('')
    setSelectedSku(null)
    setSelectedBaseId(null)
    setSelectedBaseName('')
    setWear('')
    setEdition('')
    setFloatMin('')
    setFloatMax('')
    setPatternTier('')
    setMinStickers('')
    setRequiredSticker('')
    setCertifiedOnly(false)
    setFeaturedOnly(false)
    setCraftedOnly(false)
    setQuantity(1)
    setPriceInput('')
    setPartialFill(true)
    setDurationMs(String(DURATION_OPTIONS[0].value))
    setTitle('')
    setSubmitError(null)
    setTouched(false)
  }

  const mutation = useMutation({
    mutationFn: async (body: WantedAdRequest) => wantedApi.create(body),
    onSuccess: (ad) => {
      invalidateVenues(queryClient)
      toast.success(
        `Escrowed ${formatUsd(ad.escrow_remaining_cents)} from your Vault Balance. Bots and profiles can now fulfill it.`,
        'Wanted ad posted',
      )
      reset()
      onClose()
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Could not post wanted ad')
    },
  })

  const submit = () => {
    setTouched(true)
    if (!canSubmit) {
      return
    }
    const criteria: WantedCriteria = {}
    if (targetMode === 'sku' && selectedSku) {
      criteria.sku = selectedSku.sku
    } else if (targetMode === 'base' && selectedBaseId) {
      criteria.base_id = selectedBaseId
    }
    if (wear) criteria.wear = wear
    if (edition) criteria.edition = edition
    if (typeof floatMinMicro === 'number') criteria.float_min_micro = floatMinMicro
    if (typeof floatMaxMicro === 'number') criteria.float_max_micro = floatMaxMicro
    if (patternTier.trim()) criteria.pattern_tier = patternTier.trim()
    if (minStickersParsed != null && minStickersParsed > 0) criteria.min_stickers = minStickersParsed
    if (requiredSticker.trim()) criteria.required_sticker_sku = requiredSticker.trim()
    if (certifiedOnly) criteria.certified_only = true
    if (featuredOnly) criteria.featured_only = true
    if (craftedOnly) criteria.crafted_only = true
    setSubmitError(null)
    mutation.mutate({
      criteria,
      quantity,
      price_per_unit_cents: priceCents ?? 0,
      partial_fill: partialFill,
      duration_ms: Number(durationMs),
      title: title.trim(),
    })
  }

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!mutation.isPending) {
          onClose()
        }
      }}
      title="Post a wanted ad"
      description="Escrow qty × price from your Vault Balance. Sellers get paid from escrow with no fee when they deliver matching items."
      size="lg"
      footer={
        <>
          <Button
            variant="ghost"
            onClick={() => {
              reset()
              onClose()
            }}
            disabled={mutation.isPending}
          >
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={mutation.isPending}
            disabled={mutation.isPending || (touched && !canSubmit)}
            onClick={submit}
          >
            Post ad · escrow {priceCents != null ? formatUsd(escrowCents) : '—'}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <section className="space-y-2.5">
          <div className="flex items-center justify-between">
            <h3 className="micro-label text-text3">1 · Match target</h3>
            <div className="flex gap-1 rounded-lg border border-line bg-bg/60 p-0.5">
              {(['sku', 'base'] as const).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  onClick={() => setTargetMode(mode)}
                  className={cn(
                    'rounded-md px-2.5 py-1 text-[11px] font-semibold transition-colors',
                    targetMode === mode ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
                  )}
                >
                  {mode === 'sku' ? 'Exact SKU' : 'Base item (any variant)'}
                </button>
              ))}
            </div>
          </div>
          <SearchInput
            value={query}
            onChange={setQuery}
            placeholder="Search catalog by name, weapon or collection (min 2 chars)…"
          />
          {selectedSku && targetMode === 'sku' && (
            <div className="flex items-center gap-2 rounded-control border border-cyan/30 bg-cyan/6 px-3 py-2 text-xs">
              <Check className="size-3.5 text-cyan" aria-hidden />
              <span className="min-w-0 flex-1 truncate font-semibold text-text">{selectedSku.name}</span>
              <Badge tone="cyan">{prettySkuName(selectedSku.sku)}</Badge>
              <button type="button" className="text-[11px] text-text3 underline" onClick={() => setSelectedSku(null)}>
                Change
              </button>
            </div>
          )}
          {selectedBaseId && targetMode === 'base' && (
            <div className="flex items-center gap-2 rounded-control border border-cyan/30 bg-cyan/6 px-3 py-2 text-xs">
              <Check className="size-3.5 text-cyan" aria-hidden />
              <span className="min-w-0 flex-1 truncate font-semibold text-text">{selectedBaseName}</span>
              <Badge tone="cyan">Any wear / edition</Badge>
              <button
                type="button"
                className="text-[11px] text-text3 underline"
                onClick={() => {
                  setSelectedBaseId(null)
                  setSelectedBaseName('')
                }}
              >
                Change
              </button>
            </div>
          )}
          {debounced.length >= 2 && (
            <div className="max-h-[190px] space-y-1 overflow-y-auto rounded-xl border border-line bg-bg/50 p-1.5">
              {searchQuery.isLoading ? (
                <p className="p-3 text-center text-xs text-text3">Searching catalog…</p>
              ) : searchQuery.isError ? (
                <InlineError error={searchQuery.error} />
              ) : (targetMode === 'sku' ? results : baseOptions).length === 0 ? (
                <p className="flex items-center justify-center gap-1.5 p-3 text-center text-xs text-text3">
                  <Search className="size-3.5" aria-hidden /> No catalog items match “{debounced}”.
                </p>
              ) : targetMode === 'sku' ? (
                results.map((item) => (
                  <button
                    key={item.sku}
                    type="button"
                    onClick={() => {
                      setSelectedSku(item)
                      setSelectedBaseId(null)
                      if (item.wear) setWear(item.wear)
                      if (item.edition) setEdition(item.edition)
                    }}
                    className={cn(
                      'flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-white/5',
                      selectedSku?.sku === item.sku && 'bg-cyan/8',
                    )}
                  >
                    <span className="min-w-0">
                      <span className="block truncate text-xs font-semibold text-text">{item.name}</span>
                      <span className="block truncate text-[10px] text-text3">
                        {item.wear_name ?? 'Stackable'}
                        {item.edition && item.edition !== 'normal' ? ` · ${item.edition}` : ''} · FVM{' '}
                        {formatUsd(item.fvm_cents)}
                      </span>
                    </span>
                    <span
                      className="size-2.5 shrink-0 rounded-full"
                      style={{ backgroundColor: item.rarity_color }}
                      aria-hidden
                    />
                  </button>
                ))
              ) : (
                baseOptions.map((item) => (
                  <button
                    key={item.base_id}
                    type="button"
                    onClick={() => {
                      setSelectedBaseId(item.base_id)
                      setSelectedBaseName(item.base_name)
                      setSelectedSku(null)
                    }}
                    className={cn(
                      'flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-white/5',
                      selectedBaseId === item.base_id && 'bg-cyan/8',
                    )}
                  >
                    <span className="min-w-0">
                      <span className="block truncate text-xs font-semibold text-text">{item.base_name}</span>
                      <span className="block truncate text-[10px] text-text3">
                        {item.category_name} · {item.rarity_name}
                      </span>
                    </span>
                    <Badge tone="outline">Base</Badge>
                  </button>
                ))
              )}
            </div>
          )}
          {touched && criteriaError && <p className="text-[11px] text-loss">{criteriaError}</p>}
        </section>

        <section className="grid gap-3 sm:grid-cols-2">
          <label className="space-y-1">
            <span className="micro-label text-text3">Wear filter</span>
            <Select
              value={wear}
              onChange={setWear}
              size="sm"
              options={[{ value: '', label: 'Any wear' }, ...WEAR_OPTIONS.map((o) => ({ value: o.value, label: o.label }))]}
            />
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Edition filter</span>
            <Select
              value={edition}
              onChange={setEdition}
              size="sm"
              options={[
                { value: '', label: 'Any edition' },
                ...EDITION_OPTIONS.map((o) => ({ value: o.value, label: o.label })),
              ]}
            />
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Float min (0–1)</span>
            <input
              value={floatMin}
              onChange={(event) => setFloatMin(event.target.value)}
              inputMode="decimal"
              placeholder="Any"
              className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-cyan/50"
            />
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Float max (0–1)</span>
            <input
              value={floatMax}
              onChange={(event) => setFloatMax(event.target.value)}
              inputMode="decimal"
              placeholder="Any"
              className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-cyan/50"
            />
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Pattern tier (optional)</span>
            <input
              value={patternTier}
              onChange={(event) => setPatternTier(event.target.value)}
              placeholder="e.g. ruby, fade"
              className="h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-cyan/50"
            />
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Min stickers (optional)</span>
            <input
              value={minStickers}
              onChange={(event) => setMinStickers(event.target.value.replace(/[^\d]/g, ''))}
              inputMode="numeric"
              placeholder="0"
              className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-cyan/50"
            />
          </label>
          {floatError && <p className="text-[11px] text-loss sm:col-span-2">{floatError}</p>}
          {minStickersError && <p className="text-[11px] text-loss sm:col-span-2">{minStickersError}</p>}
          <label className="space-y-1 sm:col-span-2">
            <span className="micro-label text-text3">Required sticker SKU (optional)</span>
            <input
              value={requiredSticker}
              onChange={(event) => setRequiredSticker(event.target.value)}
              placeholder="Sticker SKU that must be applied"
              className="h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none focus:border-cyan/50"
            />
          </label>
          <div className="flex flex-wrap gap-3 sm:col-span-2">
            {[
              { label: 'Certified only', checked: certifiedOnly, set: setCertifiedOnly },
              { label: 'Featured only', checked: featuredOnly, set: setFeaturedOnly },
              { label: 'Sticker-crafted only', checked: craftedOnly, set: setCraftedOnly },
            ].map((toggle) => (
              <label key={toggle.label} className="inline-flex cursor-pointer items-center gap-2 text-xs text-text2">
                <input
                  type="checkbox"
                  checked={toggle.checked}
                  onChange={(event) => toggle.set(event.target.checked)}
                  className="size-3.5 accent-[var(--color-cyan)]"
                />
                {toggle.label}
              </label>
            ))}
          </div>
        </section>

        <section className="grid gap-3 sm:grid-cols-2">
          <div className="space-y-1">
            <span className="micro-label text-text3">Quantity</span>
            <QuantityStepper value={quantity} min={1} max={99} onChange={setQuantity} label="Quantity" />
          </div>
          <label className="space-y-1">
            <span className="micro-label text-text3">Price per unit (USD)</span>
            <div className="relative">
              <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">$</span>
              <input
                value={priceInput}
                onChange={(event) => setPriceInput(event.target.value)}
                inputMode="decimal"
                placeholder="0.00"
                className={cn(
                  'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                  priceInput && priceError ? 'border-loss/60' : 'border-line focus:border-cyan/50',
                )}
              />
            </div>
            {touched && priceError && <p className="text-[11px] text-loss">{priceError}</p>}
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Expires after</span>
            <Select value={durationMs} onChange={setDurationMs} options={DURATION_OPTIONS} />
          </label>
          <label className="space-y-1">
            <span className="micro-label text-text3">Title (optional)</span>
            <input
              value={title}
              onChange={(event) => setTitle(event.target.value.slice(0, 120))}
              placeholder="e.g. Looking for a low-float Redline"
              className="h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-cyan/50"
            />
          </label>
          <label className="inline-flex cursor-pointer items-start gap-2 text-xs text-text2 sm:col-span-2">
            <input
              type="checkbox"
              checked={partialFill}
              onChange={(event) => setPartialFill(event.target.checked)}
              className="mt-0.5 size-3.5 accent-[var(--color-cyan)]"
            />
            <span>
              Allow partial fills
              <span className="block text-[10px] text-text3">
                Sellers can deliver any quantity up to the remaining amount. Otherwise a fill must match all
                remaining units.
              </span>
            </span>
          </label>
        </section>

        <div
          className={cn(
            'flex items-center justify-between gap-3 rounded-xl border px-3 py-2.5 text-xs',
            escrowShortfall ? 'border-loss/35 bg-loss/8' : 'border-gold/30 bg-gold/8',
          )}
        >
          <div>
            <p className="font-display text-xs font-semibold text-text">Escrow total (qty × price)</p>
            <p className="mt-0.5 text-[10px] text-text3">
              Vault Balance {formatUsd(vaultBalanceCents)} · refunded for unfilled units on cancel/expiry.
            </p>
          </div>
          <div className="text-right">
            <p className={cn('num text-sm font-semibold', escrowShortfall ? 'text-loss' : 'text-gold')}>
              {priceCents != null ? formatUsd(escrowCents) : '—'}
            </p>
            {escrowShortfall && <p className="text-[10px] text-loss">Insufficient Vault Balance</p>}
          </div>
        </div>

        {submitError != null && <InlineError error={submitError} />}
      </div>
    </Modal>
  )
}
