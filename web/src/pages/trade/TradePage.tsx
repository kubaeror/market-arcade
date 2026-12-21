import { useCallback, useEffect, useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Link, useSearchParams } from 'react-router-dom'
import {
  ChevronLeft,
  ChevronRight,
  History,
  RotateCcw,
  SlidersHorizontal,
  Store,
  Wallet,
  X,
} from 'lucide-react'

import { errorMessage } from '../../api/client'
import { exchangeApi } from '../../api/endpoints'
import type {
  ExchangeOffer,
  ExchangeOfferRequest,
  ExchangePreview,
  TradeInventoryItem,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useMe } from '../../hooks/queries'
import { useExchangePartners, useTradeItems } from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  selectionUnitCount,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import {
  activeTradeFilterCount,
  DEFAULT_TRADE_FILTERS,
  parseTradeFilters,
  TRADE_SORTS,
  tradeFiltersToApiParams,
  writeTradeFiltersToParams,
  type TradeFilters,
} from '../../lib/tradeFilters'
import {
  buildTradeOfferRequest,
  cardFromTradeItem,
  parseTopupInput,
  tradeStatusToast,
} from '../../lib/trade'
import { Button } from '../../components/ui/Button'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
import { Drawer } from '../../components/ui/Drawer'
import { Select } from '../../components/ui/Select'
import { Skeleton } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { TradeFilterSidebar } from '../../components/trade/TradeFilterSidebar'
import { TradeInventoryPanel } from '../../components/trade/TradeInventoryPanel'
import { TradeItemCard } from '../../components/trade/TradeItemCard'
import { TradeOfferBar } from '../../components/trade/TradeOfferBar'

const GRID_CLASS =
  'grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-4 min-[1680px]:grid-cols-5'

function activeChips(filters: TradeFilters): Array<{ key: string; label: string; clear: Partial<TradeFilters> }> {
  const chips: Array<{ key: string; label: string; clear: Partial<TradeFilters> }> = []
  if (filters.search.trim()) {
    chips.push({ key: 'search', label: `Search: ${filters.search.trim()}`, clear: { search: '' } })
  }
  if (filters.category) {
    chips.push({ key: 'category', label: `Category: ${filters.category}`, clear: { category: '' } })
  }
  if (filters.categories) {
    chips.push({
      key: 'categories',
      label: `Categories: ${filters.categories.split(',').join(', ')}`,
      clear: { categories: '' },
    })
  }
  if (filters.wear) {
    chips.push({
      key: 'wear',
      label: `Exterior: ${filters.wear.split(',').map((w) => w.toUpperCase()).join(', ')}`,
      clear: { wear: '' },
    })
  }
  if (filters.edition) {
    chips.push({ key: 'edition', label: `Edition: ${filters.edition}`, clear: { edition: '' } })
  }
  if (filters.rarity) {
    chips.push({ key: 'rarity', label: `Rarity: ${filters.rarity}`, clear: { rarity: '' } })
  }
  if (filters.collection) {
    chips.push({ key: 'collection', label: `Collection: ${filters.collection}`, clear: { collection: '' } })
  }
  if (filters.patternTier) {
    chips.push({ key: 'pattern', label: `Pattern: ${filters.patternTier}`, clear: { patternTier: '' } })
  }
  if (filters.priceMinCents) {
    chips.push({
      key: 'price_min',
      label: `Min ${formatUsd(Number(filters.priceMinCents))}`,
      clear: { priceMinCents: '' },
    })
  }
  if (filters.priceMaxCents) {
    chips.push({
      key: 'price_max',
      label: `Max ${formatUsd(Number(filters.priceMaxCents))}`,
      clear: { priceMaxCents: '' },
    })
  }
  if (filters.minDiscountBps) {
    chips.push({
      key: 'discount',
      label: `Discount ≥ ${(Number(filters.minDiscountBps) / 100).toFixed(0)}%`,
      clear: { minDiscountBps: '' },
    })
  }
  if (filters.onlyBelowSteam) {
    chips.push({ key: 'below_steam', label: 'Below Steam', clear: { onlyBelowSteam: false } })
  }
  if (filters.floatMinMicro) {
    chips.push({
      key: 'float_min',
      label: `Float ≥ ${(Number(filters.floatMinMicro) / 1_000_000).toFixed(4)}`,
      clear: { floatMinMicro: '' },
    })
  }
  if (filters.floatMaxMicro) {
    chips.push({
      key: 'float_max',
      label: `Float ≤ ${(Number(filters.floatMaxMicro) / 1_000_000).toFixed(4)}`,
      clear: { floatMaxMicro: '' },
    })
  }
  if (filters.hasStickers) {
    chips.push({ key: 'stickers', label: 'With stickers', clear: { hasStickers: false } })
  }
  if (filters.minStickers) {
    chips.push({
      key: 'min_stickers',
      label: `${filters.minStickers}+ stickers`,
      clear: { minStickers: '' },
    })
  }
  if (filters.lock === 'instant') {
    chips.push({ key: 'lock', label: 'Instant only', clear: { lock: 'any' } })
  }
  return chips
}

function SummaryRow({ label, value, strong }: { label: string; value: string; strong?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-4 text-xs">
      <span className="text-text3">{label}</span>
      <span className={cn('num font-medium text-text', strong && 'font-bold text-white')}>{value}</span>
    </div>
  )
}

export function TradePage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const queryClient = useQueryClient()
  const toast = useToast()
  const meQuery = useMe()
  const me = meQuery.data
  const profileId = me?.id ?? ''
  const liveNow = useWorldNow()

  const filters = useMemo(() => parseTradeFilters(searchParams), [searchParams])
  const updateFilters = useCallback(
    (patch: Partial<TradeFilters>) => {
      const current = parseTradeFilters(searchParams)
      const next = { ...current, ...patch }
      setSearchParams(writeTradeFiltersToParams(searchParams, next), { replace: true })
    },
    [searchParams, setSearchParams],
  )
  const resetFilters = useCallback(() => {
    setSearchParams(writeTradeFiltersToParams(searchParams, DEFAULT_TRADE_FILTERS), { replace: true })
  }, [searchParams, setSearchParams])

  const partnersQuery = useExchangePartners()
  const partners = useMemo(() => partnersQuery.data?.items ?? [], [partnersQuery.data?.items])
  const requestedPartner = searchParams.get('partner')?.trim() || 'trade_desk'
  const [partnerId, setPartnerId] = useState(requestedPartner)

  useEffect(() => {
    if (partners.length === 0) {
      return
    }
    const requested = searchParams.get('partner')?.trim() || 'trade_desk'
    const match = partners.find((partner) => partner.id === requested && partner.unlocked)
    if (match) {
      if (partnerId !== match.id) {
        setPartnerId(match.id)
      }
      return
    }
    const fallback =
      partners.find((partner) => partner.id === 'trade_desk' && partner.unlocked) ??
      partners.find((partner) => partner.unlocked)
    if (fallback && partnerId !== fallback.id) {
      setPartnerId(fallback.id)
    }
  }, [partners, searchParams, partnerId])

  const apiParams = useMemo(
    () => tradeFiltersToApiParams(filters, partnerId),
    [filters, partnerId],
  )
  const tradeQuery = useTradeItems(apiParams)
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const items = tradeQuery.data?.items ?? []
  const inventoryItems = inventoryQuery.data?.items ?? []
  const facets = tradeQuery.data?.facets
  const worldTimeMs = tradeQuery.data?.world_time_ms ?? liveNow
  const selectedPartner =
    partners.find((partner) => partner.id === partnerId) ?? tradeQuery.data?.partner ?? null
  const partnerName = selectedPartner?.name ?? 'VAULT730 Trade Desk'

  const [give, setGive] = useState<ItemSelection>(clearSelection())
  const [receive, setReceive] = useState<ItemSelection>(clearSelection())
  const [profileTopup, setProfileTopup] = useState('')
  const [partnerTopup, setPartnerTopup] = useState('')
  const [autoCover, setAutoCover] = useState(false)
  const [preview, setPreview] = useState<ExchangePreview | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [lastOffer, setLastOffer] = useState<ExchangeOffer | null>(null)
  const [inventoryOpen, setInventoryOpen] = useState(false)
  const [filtersOpen, setFiltersOpen] = useState(false)

  // Reset selection/offer state whenever the partner changes.
  const previousPartner = useMemo(() => ({ id: partnerId }), [partnerId])
  useEffect(() => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setAutoCover(false)
    setPreview(null)
    setPreviewError(null)
    setPreviewLoading(false)
    setSubmitError(null)
    setConfirmOpen(false)
    setLastOffer(null)
  }, [previousPartner.id])

  const handlePartnerChange = (nextId: string) => {
    setPartnerId(nextId)
    const params = new URLSearchParams(searchParams)
    if (nextId === 'trade_desk') {
      params.delete('partner')
    } else {
      params.set('partner', nextId)
    }
    setSearchParams(params, { replace: true })
  }

  const profileTopupParsed = useMemo(() => parseTopupInput(profileTopup), [profileTopup])
  const partnerTopupParsed = useMemo(() => parseTopupInput(partnerTopup), [partnerTopup])
  const topupError = profileTopupParsed.error ?? partnerTopupParsed.error
  const giveCount = selectionUnitCount(give)
  const receiveCount = selectionUnitCount(receive)
  const hasTerms =
    give.instances.length > 0 ||
    give.stacks.length > 0 ||
    receive.instances.length > 0 ||
    receive.stacks.length > 0 ||
    (profileTopupParsed.cents ?? 0) > 0 ||
    (partnerTopupParsed.cents ?? 0) > 0

  const requestBody = useMemo<ExchangeOfferRequest | null>(() => {
    if (profileTopupParsed.cents == null || partnerTopupParsed.cents == null) {
      return null
    }
    return buildTradeOfferRequest({
      partnerId,
      giveInstances: give.instances,
      giveStacks: give.stacks,
      receiveInstances: receive.instances,
      receiveStacks: receive.stacks,
      profileTopupCents: profileTopupParsed.cents,
      partnerTopupCents: partnerTopupParsed.cents,
    })
  }, [partnerId, give, receive, profileTopupParsed.cents, partnerTopupParsed.cents])

  const termsSignature = useMemo(() => JSON.stringify(requestBody ?? null), [requestBody])

  useEffect(() => {
    if (!requestBody || !hasTerms) {
      setPreview(null)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    let cancelled = false
    setPreviewLoading(true)
    setPreviewError(null)
    const timer = window.setTimeout(() => {
      exchangeApi
        .preview(requestBody)
        .then((response) => {
          if (!cancelled) {
            setPreview(response)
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
    }, 220)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
    // termsSignature captures the full request body.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [termsSignature, hasTerms, previewNonce])

  // One-click auto-cover: when enabled, use the server's countered top-up
  // amount (never browser math) and re-preview until accepted.
  useEffect(() => {
    if (!autoCover || !preview || preview.decision !== 'counter') {
      return
    }
    const counter = preview.counter_profile_topup_cents
    if (counter == null) {
      return
    }
    const current = parseTopupInput(profileTopup).cents
    if (current === counter) {
      return
    }
    setProfileTopup((counter / 100).toFixed(2))
  }, [autoCover, preview, profileTopup])

  const mutation = useMutation({
    mutationFn: (body: ExchangeOfferRequest) => exchangeApi.createOffer(body),
    onSuccess: (offer) => {
      invalidateVenues(queryClient)
      const notice = tradeStatusToast(offer.status)
      toast[notice.tone](notice.message, notice.title)
      setConfirmOpen(false)
      setSubmitError(null)
      setGive(clearSelection())
      setReceive(clearSelection())
      setProfileTopup('')
      setPartnerTopup('')
      setAutoCover(false)
      setPreview(null)
      setLastOffer(offer)
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Trade not accepted')
    },
  })

  const canSubmit =
    Boolean(preview) &&
    Boolean(requestBody) &&
    !previewLoading &&
    !topupError &&
    preview?.items_valid === true &&
    preview?.profile_can_afford === true &&
    preview?.partner_can_afford === true &&
    (preview?.decision === 'accept' || preview?.decision === 'manual') &&
    !mutation.isPending

  const clearOffer = () => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setAutoCover(false)
    setPreview(null)
    setPreviewError(null)
    setSubmitError(null)
    setLastOffer(null)
    setConfirmOpen(false)
  }

  const toggleSiteItem = (item: TradeInventoryItem) => {
    if (item.locked) {
      return
    }
    if (item.kind === 'instance') {
      setReceive(toggleSelectionInstance(receive, item.instance_id ?? ''))
    } else {
      const selectedQty = receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0
      setReceive(
        setSelectionStackQty(receive, item.sku, selectedQty > 0 ? 0 : 1, item.qty),
      )
    }
  }

  const chips = activeChips(filters)
  const activeCount = activeTradeFilterCount(filters)
  const vaultBalanceCents = me?.balances.vault_cents ?? 0
  const page = tradeQuery.data?.page ?? filters.page
  const totalPages = tradeQuery.data?.total_pages ?? 1
  const total = tradeQuery.data?.total ?? 0
  const isFetching = tradeQuery.isFetching && Boolean(tradeQuery.data)

  const filterPanel = (
    <TradeFilterSidebar
      filters={filters}
      facets={facets}
      profileId={profileId}
      vaultBalanceCents={vaultBalanceCents}
      onChange={updateFilters}
      onReset={resetFilters}
    />
  )

  const inventoryPanel = (
    <TradeInventoryPanel
      items={inventoryItems}
      selection={give}
      onChange={setGive}
      worldTimeMs={worldTimeMs}
      loading={inventoryQuery.isLoading}
      error={inventoryQuery.isError ? inventoryQuery.error : undefined}
      onRetry={() => void inventoryQuery.refetch()}
    />
  )

  return (
    <div className="mx-auto max-w-[1780px] space-y-3 px-3 py-3 lg:px-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-3">
          <h1 className="font-display text-xl leading-none font-bold tracking-tight text-white">
            Trade
          </h1>
          <nav
            aria-label="Trade sections"
            className="flex items-center gap-1 rounded-full border border-line bg-surface/80 p-0.5"
          >
            <button
              type="button"
              aria-current="page"
              className="rounded-full bg-purple px-3 py-1 text-xs font-semibold text-white"
            >
              Trade
            </button>
            <button
              type="button"
              onClick={() => window.dispatchEvent(new Event('vault:open-instant-sell'))}
              className="rounded-full px-3 py-1 text-xs font-medium text-text2 transition-colors hover:text-white"
            >
              Sell
            </button>
            <Link
              to="/exchange?tab=history"
              className="inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs font-medium text-text2 transition-colors hover:text-white"
            >
              <History className="size-3" aria-hidden /> History
            </Link>
            <Link
              to="/exchange"
              className="rounded-full px-3 py-1 text-[11px] font-medium text-text3 transition-colors hover:text-lavender"
            >
              All desks
            </Link>
          </nav>
        </div>
        <div className="flex items-center gap-1.5 lg:hidden">
          <Button
            variant="secondary"
            size="xs"
            onClick={() => setInventoryOpen(true)}
            leftIcon={<Wallet className="size-3.5" />}
          >
            Your inventory ({inventoryItems.length})
          </Button>
          <Button
            variant="secondary"
            size="xs"
            onClick={() => setFiltersOpen(true)}
            leftIcon={<SlidersHorizontal className="size-3.5" />}
          >
            Filters{activeCount > 0 ? ` (${activeCount})` : ''}
          </Button>
        </div>
      </div>

      <TradeOfferBar
        vaultBalanceCents={vaultBalanceCents}
        hasTerms={hasTerms}
        giveCount={giveCount}
        receiveCount={receiveCount}
        profileTopup={profileTopup}
        partnerTopup={partnerTopup}
        onProfileTopupChange={setProfileTopup}
        onPartnerTopupChange={setPartnerTopup}
        profileTopupError={profileTopupParsed.error}
        partnerTopupError={partnerTopupParsed.error}
        preview={preview}
        previewLoading={previewLoading}
        previewError={previewError}
        onRetryPreview={() => setPreviewNonce((value) => value + 1)}
        autoCover={autoCover}
        onToggleAutoCover={setAutoCover}
        onCoverCounter={(cents) => setProfileTopup((cents / 100).toFixed(2))}
        onClear={clearOffer}
        canSubmit={canSubmit}
        isPending={mutation.isPending}
        onSubmit={() => {
          setSubmitError(null)
          setConfirmOpen(true)
        }}
        partnerName={partnerName}
        lastOfferMessage={lastOffer ? `${lastOffer.status} · ${lastOffer.id}` : null}
      />

      {lastOffer && (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-2 rounded-panel border border-mint/30 bg-mint/8 px-3 py-2 text-xs text-text"
        >
          <span>
            <span className="font-semibold capitalize">{lastOffer.status}</span> trade{' '}
            <span className="num text-text2">{lastOffer.id}</span> with {partnerName}.
          </span>
          <span className="flex items-center gap-3">
            <Link to="/exchange?tab=offers" className="font-semibold text-mint hover:underline">
              View offers
            </Link>
            <Link to="/exchange?tab=history" className="font-semibold text-lavender hover:underline">
              History
            </Link>
          </span>
        </div>
      )}

      <div className="grid gap-3 lg:grid-cols-[248px_minmax(0,1fr)] xl:grid-cols-[260px_248px_minmax(0,1fr)]">
        <aside className="hidden xl:block" aria-label="Your inventory">
          <div className="sticky top-[168px] max-h-[calc(100vh-180px)] overflow-y-auto rounded-panel border border-line bg-surface p-3">
            {inventoryPanel}
          </div>
        </aside>

        <aside className="hidden lg:block" aria-label="Trade filters">
          <div className="sticky top-[168px] max-h-[calc(100vh-180px)] overflow-y-auto rounded-panel border border-line bg-surface p-3">
            {filterPanel}
          </div>
        </aside>

        <div className="min-w-0 space-y-2.5">
          <div className="flex flex-wrap items-center gap-2 rounded-panel border border-line bg-surface px-3 py-2">
            <label className="flex min-w-0 items-center gap-2 text-[11px] text-text3">
              <span className="whitespace-nowrap">Trade with:</span>
              <Select
                aria-label="Trade partner"
                size="sm"
                value={partnerId}
                onChange={handlePartnerChange}
                containerClassName="min-w-[170px] max-w-[260px]"
                options={
                  partners.length > 0
                    ? partners.map((partner) => ({
                        value: partner.id,
                        label: partner.unlocked ? partner.name : `${partner.name} (locked)`,
                        disabled: !partner.unlocked,
                      }))
                    : [{ value: 'trade_desk', label: 'VAULT730 Trade Desk' }]
                }
              />
            </label>
            {selectedPartner && (
              <span className="num hidden text-[11px] text-text3 sm:inline">
                {selectedPartner.inventory_positions} positions ·{' '}
                {formatUsd(selectedPartner.vault_balance_cents)} partner Vault
              </span>
            )}
            {partnersQuery.isError && (
              <InlineError error={partnersQuery.error} onRetry={() => void partnersQuery.refetch()} />
            )}
            <div className="ml-auto flex flex-wrap items-center gap-2">
              <span className="text-[11px] text-text3">
                <span className="num font-semibold text-text2">{total.toLocaleString('en-US')}</span>{' '}
                items
              </span>
              <Select
                aria-label="Sort trade items"
                size="sm"
                value={filters.sort}
                onChange={(value) => updateFilters({ sort: value as TradeFilters['sort'], page: 1 })}
                containerClassName="w-[190px] sm:w-[230px]"
                options={TRADE_SORTS.map((option) => ({
                  value: option.value,
                  label: option.label,
                }))}
              />
              <button
                type="button"
                aria-pressed={filters.onlyBelowSteam}
                onClick={() =>
                  updateFilters({ onlyBelowSteam: !filters.onlyBelowSteam, page: 1 })
                }
                className={cn(
                  'h-8 rounded-control border px-2.5 text-[11px] font-medium transition-colors',
                  filters.onlyBelowSteam
                    ? 'border-mint/45 bg-mint/12 text-mint'
                    : 'border-line bg-bg/50 text-text2 hover:border-line-strong hover:text-text',
                )}
              >
                Only below Steam
              </button>
            </div>
          </div>

          {chips.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5" aria-label="Active filters">
              <span className="flex items-center gap-1 text-[11px] text-text3">
                <SlidersHorizontal className="size-3" aria-hidden /> {activeCount} active
              </span>
              {chips.map((chip) => (
                <button
                  key={chip.key}
                  type="button"
                  onClick={() => updateFilters({ ...chip.clear, page: 1 })}
                  className="inline-flex items-center gap-1 rounded-full border border-purple/35 bg-purple/12 px-2 py-0.5 text-[10px] text-lavender transition-colors hover:bg-purple/25"
                  aria-label={`Remove filter ${chip.label}`}
                >
                  {chip.label}
                  <X className="size-2.5" aria-hidden />
                </button>
              ))}
              <button
                type="button"
                onClick={resetFilters}
                className="inline-flex items-center gap-1 text-[11px] font-semibold text-lavender hover:underline"
              >
                <RotateCcw className="size-3" aria-hidden /> Reset
              </button>
            </div>
          )}

          {tradeQuery.isError && tradeQuery.data && (
            <ErrorState
              error={tradeQuery.error}
              title="Quote refresh failed — showing the last loaded inventory"
              onRetry={() => void tradeQuery.refetch()}
              compact
            />
          )}

          {tradeQuery.isLoading && !tradeQuery.data ? (
            <div className={GRID_CLASS} aria-label="Loading Trade inventory">
              {Array.from({ length: 10 }).map((_, index) => (
                <div key={index} className="rounded-[9px] border border-line bg-surface p-2">
                  <Skeleton className="h-4 w-16" />
                  <Skeleton className="mt-1 aspect-[4/3] w-full rounded-[6px]" />
                  <Skeleton className="mt-2 h-3.5 w-4/5" />
                  <Skeleton className="mt-1 h-2.5 w-1/2" />
                  <Skeleton className="mt-2 h-4 w-1/3" />
                </div>
              ))}
            </div>
          ) : tradeQuery.isError && !tradeQuery.data ? (
            <ErrorState
              error={tradeQuery.error}
              title="Could not load Trade inventory"
              onRetry={() => void tradeQuery.refetch()}
            />
          ) : items.length === 0 ? (
            <EmptyState
              icon={<Store className="size-5" />}
              title="No Trade items match these filters"
              description="Try clearing a filter, widening the price range or switching partner. Below-Steam pricing and stock refresh from the live world."
              action={
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={resetFilters}
                  leftIcon={<RotateCcw className="size-3.5" />}
                >
                  Reset filters
                </Button>
              }
            />
          ) : (
            <div
              className={cn(
                GRID_CLASS,
                'transition-opacity',
                isFetching && 'opacity-75',
              )}
              data-testid="trade-grid"
            >
              {items.map((item) => {
                const key = `${item.kind}:${item.instance_id ?? item.sku}`
                const isInstance = item.kind === 'instance'
                const instanceId = item.instance_id ?? ''
                const selected = isInstance
                  ? receive.instances.includes(instanceId)
                  : (receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) > 0
                return (
                  <TradeItemCard
                    key={key}
                    item={cardFromTradeItem(item)}
                    mode="site"
                    selected={selected}
                    disabled={item.locked}
                    worldTimeMs={worldTimeMs}
                    onToggle={() => toggleSiteItem(item)}
                    onQtyChange={(qty) =>
                      setReceive(setSelectionStackQty(receive, item.sku, qty, item.qty))
                    }
                    maxQty={item.qty}
                  />
                )
              })}
            </div>
          )}

          {totalPages > 1 && (
            <nav
              aria-label="Trade pagination"
              className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface px-3 py-2"
            >
              <p className="num text-[11px] text-text3">
                Page <span className="text-text2">{page}</span> of{' '}
                <span className="text-text2">{totalPages}</span> · {total.toLocaleString('en-US')}{' '}
                items
              </p>
              <div className="flex items-center gap-1.5">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={page <= 1 || tradeQuery.isFetching}
                  onClick={() => updateFilters({ page: Math.max(1, page - 1) })}
                  leftIcon={<ChevronLeft className="size-3.5" />}
                >
                  Previous
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={page >= totalPages || tradeQuery.isFetching}
                  onClick={() => updateFilters({ page: Math.min(totalPages, page + 1) })}
                  rightIcon={<ChevronRight className="size-3.5" />}
                >
                  Next
                </Button>
              </div>
            </nav>
          )}
        </div>
      </div>

      <Drawer
        open={inventoryOpen}
        onClose={() => setInventoryOpen(false)}
        side="left"
        width="sm"
        title="Your inventory"
      >
        {inventoryPanel}
      </Drawer>
      <Drawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        side="right"
        width="sm"
        title="Trade filters"
      >
        {filterPanel}
      </Drawer>

      <ConfirmDialog
        open={confirmOpen && preview != null && requestBody != null}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        title={`Confirm trade with ${partnerName}?`}
        description="Accepted trades settle immediately and atomically."
        confirmLabel="Confirm trade"
        variant="primary"
        loading={mutation.isPending}
        disabled={!canSubmit}
        onConfirm={() => {
          if (requestBody) {
            setSubmitError(null)
            mutation.mutate(requestBody)
          }
        }}
      >
        {preview && (
          <div className="space-y-2">
            <SummaryRow label="Your offer (partner value)" value={formatUsd(preview.profile_gives_value_cents)} />
            <SummaryRow label="You receive (partner value)" value={formatUsd(preview.partner_gives_value_cents)} />
            <SummaryRow label="Exchange commission" value={formatUsd(preview.commission_cents)} />
            <SummaryRow label="Your Vault top-up" value={formatUsd(preview.profile_topup_cents)} />
            <SummaryRow label="Partner Vault top-up" value={formatUsd(preview.partner_topup_cents)} />
            <SummaryRow label="Vault required" value={formatUsd(preview.profile_required_vault_cents)} />
            <SummaryRow
              label="Vault Balance after"
              value={formatUsd(preview.profile_vault_balance_cents - preview.profile_required_vault_cents)}
              strong
            />
            {!preview.items_valid && (
              <p className="text-[11px] text-loss">One or more selected items are no longer available.</p>
            )}
            {submitError != null && <InlineError error={submitError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
