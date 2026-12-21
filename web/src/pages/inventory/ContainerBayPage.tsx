import { useEffect, useMemo, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { ArrowLeft, KeyRound, Package, RotateCcw, Search } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { containersApi } from '../../api/endpoints'
import type {
  ContainerOpenRequest,
  ContainerOpenResultResponse,
  ContainerOutcome,
  ContainerPreviewResponse,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatQty } from '../../lib/format'
import {
  CONTAINER_SORTS,
  containerTileFromStacks,
  groupContainerTiles,
  sortContainerTiles,
  type ContainerSort,
} from '../../lib/containers'
import { invalidateItemSystems } from '../../lib/invalidation'
import type { SellCandidate } from '../../lib/sell'
import {
  marketLinksFromOutcomes,
  moveSourcesFromOutcomes,
  sellCandidatesFromOutcomes,
} from '../../lib/outcomes'
import { ContainerPreviewModal } from '../../components/containers/ContainerPreviewModal'
import { ContainerResultsModal, type OutcomeLookupEntry } from '../../components/containers/ContainerResultsModal'
import { ContainerTileCard } from '../../components/containers/ContainerTile'
import { BulkMarketLinksModal, type MarketLinkEntry } from '../../components/inventory/BulkMarketLinksModal'
import { MoveToLockerModal, type MoveSourceItem } from '../../components/inventory/MoveToLockerModal'
import { SellToVaultModal } from '../../components/vault/SellToVaultModal'
import { Button } from '../../components/ui/Button'
import { SearchInput } from '../../components/ui/SearchInput'
import { Select } from '../../components/ui/Select'
import { Skeleton } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'

export function ContainerBayPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const focusSku = searchParams.get('sku')?.trim() ?? ''

  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const items = useMemo(() => inventoryQuery.data?.items ?? [], [inventoryQuery.data?.items])
  const lockers = inventoryQuery.data?.lockers ?? []
  const tiles = useMemo(() => containerTileFromStacks(items), [items])

  const [search, setSearch] = useState('')
  const [sort, setSort] = useState<ContainerSort>('opens_desc')

  const [previewRequest, setPreviewRequest] = useState<ContainerOpenRequest | null>(null)
  const [previewOpen, setPreviewOpen] = useState(false)
  const [preview, setPreview] = useState<ContainerPreviewResponse | null>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewReload, setPreviewReload] = useState(0)
  const [confirming, setConfirming] = useState(false)
  const [openError, setOpenError] = useState<unknown>(null)
  const [lastOpenRequest, setLastOpenRequest] = useState<ContainerOpenRequest | null>(null)
  const [hitThresholdCents, setHitThresholdCents] = useState(50_000)

  const [results, setResults] = useState<ContainerOpenResultResponse | null>(null)
  const [resultsOpen, setResultsOpen] = useState(false)
  const [sellOpen, setSellOpen] = useState(false)
  const [sellCandidates, setSellCandidates] = useState<SellCandidate[]>([])
  const [sellInitial, setSellInitial] = useState<Array<{ key: string; qty?: number }>>([])
  const [moveOpen, setMoveOpen] = useState(false)
  const [moveSources, setMoveSources] = useState<MoveSourceItem[]>([])
  const [bulkLinksOpen, setBulkLinksOpen] = useState(false)
  const [bulkLinks, setBulkLinks] = useState<{ entries: MarketLinkEntry[]; title: string; description?: string }>({
    entries: [],
    title: 'List selected',
  })

  useEffect(() => {
    if (!previewOpen || !previewRequest) {
      return
    }
    let cancelled = false
    setPreviewLoading(true)
    setPreviewError(null)
    setPreview(null)
    containersApi
      .preview(previewRequest)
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
  }, [previewOpen, previewRequest, previewReload])

  const startPreview = (request: ContainerOpenRequest) => {
    setPreviewRequest(request)
    setPreviewOpen(true)
    setOpenError(null)
    setPreviewError(null)
    setPreview(null)
  }

  const confirmOpen = async () => {
    if (!previewRequest || confirming) {
      return
    }
    setConfirming(true)
    setOpenError(null)
    try {
      const result = await containersApi.open(previewRequest)
      setLastOpenRequest({ ...previewRequest })
      setHitThresholdCents(preview?.big_pull_threshold_cents ?? 50_000)
      setResults(result)
      setPreviewOpen(false)
      setResultsOpen(true)
      toast.success(
        result.big_pulls > 0
          ? `${result.message} · ${result.big_pulls} BIG PULL${result.big_pulls === 1 ? '' : 'S'}!`
          : result.message,
        result.opened_qty > 1 ? `Opened ${result.opened_qty} containers` : 'Container opened',
      )
      invalidateItemSystems(queryClient)
    } catch (error) {
      setOpenError(error)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Opening failed',
      )
    } finally {
      setConfirming(false)
    }
  }

  const outcomesLocked = results ? results.lock_until_ms > results.world_time_ms : true

  const lookup = useMemo(() => {
    const map = new Map<string, OutcomeLookupEntry>()
    for (const item of items) {
      if (!map.has(item.sku)) {
        map.set(item.sku, { name: item.name, image: item.image })
      }
    }
    for (const tile of tiles) {
      if (!map.has(tile.sku)) {
        map.set(tile.sku, { name: tile.name, image: tile.image })
      }
    }
    return map
  }, [items, tiles])

  const resultsTile = results ? tiles.find((tile) => tile.sku === results.sku) : undefined
  const openAgainDisabledReason = !lastOpenRequest
    ? 'No previous opening to repeat.'
    : resultsTile && resultsTile.opensAvailable >= 1
      ? null
      : resultsTile
        ? 'Not enough containers or matching keys left to open again.'
        : 'No containers left in this stack.'

  const openAgain = () => {
    if (!lastOpenRequest || openAgainDisabledReason) {
      return
    }
    setResultsOpen(false)
    setResults(null)
    startPreview({ ...lastOpenRequest })
  }

  const reopenResultsAfterAction = () => {
    setSellOpen(false)
    setMoveOpen(false)
    setBulkLinksOpen(false)
    if (results) {
      setResultsOpen(true)
    }
  }

  const sellSelectedOutcomes = (outcomes: ContainerOutcome[]) => {
    setResultsOpen(false)
    const candidates = sellCandidatesFromOutcomes(outcomes, lookup)
    setSellCandidates(candidates)
    setSellInitial(
      candidates.map((candidate) => ({ key: candidate.key, qty: candidate.available })),
    )
    setSellOpen(true)
  }

  const moveSelectedOutcomes = (outcomes: ContainerOutcome[]) => {
    setResultsOpen(false)
    setMoveSources(moveSourcesFromOutcomes(outcomes, lookup))
    setMoveOpen(true)
  }

  const listSelectedOutcomes = (outcomes: ContainerOutcome[]) => {
    setResultsOpen(false)
    setBulkLinks({
      entries: marketLinksFromOutcomes(outcomes, lookup),
      title: 'List selected on Market',
      description:
        'Market order tickets are per SKU. Open a ticket for each selected outcome SKU to set a limit ask (outcomes remain locked until their reward timer ends).',
    })
    setBulkLinksOpen(true)
  }

  const totalContainers = tiles.reduce((sum, tile) => sum + tile.qty, 0)
  const totalOpenable = tiles.reduce((sum, tile) => sum + tile.opensAvailable, 0)
  const keylessContainers = tiles
    .filter((tile) => !tile.requiresKey)
    .reduce((sum, tile) => sum + tile.qty, 0)
  const keySkusMissing = tiles.filter(
    (tile) => tile.requiresKey && tile.keysOwned < tile.qty,
  ).length

  const filteredTiles = useMemo(() => {
    const term = search.trim().toLowerCase()
    return tiles.filter((tile) => {
      if (focusSku && tile.sku !== focusSku) {
        return false
      }
      if (!term) {
        return true
      }
      return (
        tile.name.toLowerCase().includes(term) ||
        tile.sku.toLowerCase().includes(term) ||
        (tile.keySku ?? '').toLowerCase().includes(term) ||
        tile.containerType.toLowerCase().includes(term)
      )
    })
  }, [focusSku, search, tiles])

  const sections = useMemo(
    () => groupContainerTiles(sortContainerTiles(filteredTiles, sort)),
    [filteredTiles, sort],
  )
  const hasFilters = Boolean(search.trim() || focusSku)

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-[11px] text-text3">
        <Link to="/inventory" className="inline-flex items-center gap-1 text-text2 hover:text-gold">
          <ArrowLeft className="size-3.5" aria-hidden /> Inventory
        </Link>
        <span aria-hidden>·</span>
        <span className="text-text2">Container Bay</span>
      </nav>

      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="flex items-center gap-2 font-display text-2xl font-bold tracking-tight text-text">
              <Package className="size-6 text-gold" aria-hidden /> Container Bay
            </h1>
            <span className="rounded-full border border-gold/30 bg-gold/10 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-gold uppercase">
              Cases · capsules · packages
            </span>
            {inventoryQuery.isFetching && (
              <span className="text-[11px] text-text3">Syncing supply…</span>
            )}
          </div>
          <p className="mt-1 text-xs text-text2">
            Every owned container in one place — matching keys, openable count and current-FVM EV.
            Open singly or in bulk with a full odds preview.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <SearchInput
            value={search}
            onChange={setSearch}
            placeholder="Search containers or keys…"
            inputSize="sm"
            containerClassName="w-60"
          />
          <label className="flex items-center gap-1.5 text-[11px] text-text3">
            <span className="hidden sm:inline">Sort</span>
            <Select
              aria-label="Sort containers"
              size="sm"
              value={sort}
              onChange={(value) => setSort(value as ContainerSort)}
              options={CONTAINER_SORTS}
              containerClassName="w-40"
            />
          </label>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void inventoryQuery.refetch()}
            leftIcon={<RotateCcw className="size-3.5" />}
          >
            Refresh
          </Button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2 rounded-card border border-line bg-surface/70 px-3 py-2 text-[11px] text-text3">
        <span className="inline-flex items-center gap-1.5">
          <Package className="size-3.5 text-gold" aria-hidden /> Containers owned{' '}
          <span className="num font-semibold text-text">{formatQty(totalContainers)}</span>
        </span>
        <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
        <span>
          Openable now <span className="num font-semibold text-gold">{formatQty(totalOpenable)}</span>
        </span>
        <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
        <span>
          Keyless <span className="num font-semibold text-cyan">{formatQty(keylessContainers)}</span>
        </span>
        <span className="hidden h-4 w-px bg-line sm:block" aria-hidden />
        <span className="inline-flex items-center gap-1">
          <KeyRound className="size-3.5 text-warn" aria-hidden /> Stacks needing keys{' '}
          <span className="num font-semibold text-warn">{keySkusMissing}</span>
        </span>
        {focusSku && (
          <span className="ml-auto inline-flex items-center gap-1.5 rounded-full border border-gold/30 bg-gold/10 px-2 py-0.5 text-[11px] text-gold">
            Focus: <span className="num">{focusSku}</span>
            <button
              type="button"
              onClick={() => setSearchParams({}, { replace: true })}
              className="font-semibold underline"
            >
              Clear
            </button>
          </span>
        )}
      </div>

      {inventoryQuery.isLoading && !inventoryQuery.data ? (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
          {Array.from({ length: 6 }).map((_, index) => (
            <div key={index} className="card-surface p-3">
              <Skeleton className="aspect-[4/3] w-full rounded-xl" />
              <Skeleton className="mt-3 h-4 w-3/4" />
              <Skeleton className="mt-2 h-20 w-full" />
            </div>
          ))}
        </div>
      ) : inventoryQuery.isError && !inventoryQuery.data ? (
        <ErrorState
          error={inventoryQuery.error}
          title="Could not load your containers"
          onRetry={() => void inventoryQuery.refetch()}
        />
      ) : tiles.length === 0 ? (
        <EmptyState
          icon={<Package className="size-5" />}
          title="No containers in your inventory"
          description="Buy cases, capsules or souvenir packages on VAULT730 or the Market, or claim container rewards from quests and the Armory. Containers appear here grouped by type with key requirements and EV."
          action={
            <div className="flex flex-wrap justify-center gap-2">
              <Link
                to="/vault?category=cases_capsules"
                className="inline-flex h-8 items-center rounded-[9px] bg-gradient-to-b from-[#b7a7ff] to-gold px-3 text-xs font-semibold text-[#100f14]"
              >
                Browse cases &amp; capsules
              </Link>
              <Link
                to="/inventory"
                className="inline-flex h-8 items-center rounded-[9px] border border-line px-3 text-xs font-medium text-text2 hover:text-text"
              >
                Back to inventory
              </Link>
            </div>
          }
        />
      ) : filteredTiles.length === 0 ? (
        <EmptyState
          icon={<Search className="size-5" />}
          title="No containers match this filter"
          description="Try a different search term or clear the focused container filter."
          action={
            hasFilters ? (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setSearch('')
                  if (focusSku) {
                    setSearchParams({}, { replace: true })
                  }
                }}
              >
                Clear filters
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className={cn('space-y-5', inventoryQuery.isFetching && 'opacity-85')}>
          {sections.map((section) => (
            <section key={section.kind} className="space-y-2.5">
              <header className="flex items-center justify-between gap-2">
                <h2 className="font-display text-sm font-semibold tracking-tight text-text">
                  {section.label}
                  <span className="num ml-2 text-[11px] font-normal text-text3">
                    {section.tiles.length} container SKU{section.tiles.length === 1 ? '' : 's'}
                  </span>
                </h2>
                <span className="num text-[11px] text-text3">
                  {formatQty(section.tiles.reduce((sum, tile) => sum + tile.qty, 0))} owned ·{' '}
                  {formatQty(section.tiles.reduce((sum, tile) => sum + tile.opensAvailable, 0))}{' '}
                  openable
                </span>
              </header>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
                {section.tiles.map((tile) => (
                  <ContainerTileCard key={tile.sku} tile={tile} onOpen={startPreview} />
                ))}
              </div>
            </section>
          ))}
        </div>
      )}

      <ContainerPreviewModal
        open={previewOpen}
        preview={preview}
        loading={previewLoading}
        error={previewError}
        executeError={openError}
        confirming={confirming}
        onClose={() => {
          if (!confirming) {
            setPreviewOpen(false)
          }
        }}
        onRetry={() => setPreviewReload((value) => value + 1)}
        onConfirm={() => void confirmOpen()}
      />

      <ContainerResultsModal
        open={resultsOpen && results != null && !sellOpen && !moveOpen && !bulkLinksOpen}
        result={results}
        bigPullThresholdCents={hitThresholdCents}
        outcomesLocked={outcomesLocked}
        lookup={lookup}
        onClose={() => setResultsOpen(false)}
        onSellSelected={sellSelectedOutcomes}
        onMoveSelected={moveSelectedOutcomes}
        onListSelected={listSelectedOutcomes}
        onOpenAgain={openAgain}
        openAgainDisabledReason={openAgainDisabledReason}
      />

      <SellToVaultModal
        open={sellOpen}
        onClose={reopenResultsAfterAction}
        candidates={sellCandidates}
        initialSelection={sellInitial}
        worldTimeMs={worldTimeMs}
      />

      <MoveToLockerModal
        open={moveOpen}
        onClose={reopenResultsAfterAction}
        sources={moveSources}
        lockers={lockers}
      />

      <BulkMarketLinksModal
        open={bulkLinksOpen}
        onClose={reopenResultsAfterAction}
        entries={bulkLinks.entries}
        title={bulkLinks.title}
        description={bulkLinks.description}
      />
    </div>
  )
}
