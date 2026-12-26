import { useId, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { AlertTriangle, Clock3, Tag, Trash2 } from 'lucide-react'

import { itemSystemsApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type { AppliedSticker, InventoryItem, StickerScrapeResultResponse } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatView } from '../../lib/floatView'
import {
  formatFloatMicro,
  formatRateBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { SOURCE_LABELS, inventoryLockStatusLabel, sourceLabel } from '../../lib/inventory'
import { NON_TRADABLE_REASON, NOT_TRADABLE_LABEL, isItemNonTradable } from '../../lib/tradability'
import {
  isListedOrEscrowed,
  isLockedForNonMarket,
  isLockedOnAnyPlatform,
} from '../../lib/locks'
import { invalidateItemSystems } from '../../lib/invalidation'
import { itemDisplayName, skuDisplayName } from '../../lib/skuDisplay'
import {
  isStaleStickerScrapeError,
  stickerScrapeErrorMessage,
} from '../../lib/stickerScrapeErrors'
import {
  resolvedStickerName,
  stickerIneligibleReason,
  stickerSlotsAllowed,
} from '../../lib/stickerSlots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { FloatBadges } from '../ui/FloatBadges'
import { useToast } from '../ui/ToastContext'

export type CollateralStatus = 'known' | 'pending' | 'error'

export function InstanceOverviewTab({
  entry,
  lockerName,
  worldTimeMs,
  isCollateral = false,
  collateralStatus = 'known',
  onRetryCollateral,
  onScraped,
}: {
  entry: InventoryItem
  lockerName: string
  worldTimeMs: number
  isCollateral?: boolean
  collateralStatus?: CollateralStatus
  onRetryCollateral?: () => void
  onScraped?: (result: StickerScrapeResultResponse) => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const blockedHintId = useId()
  const isInstance = entry.kind === 'instance'
  const nonTradable = isItemNonTradable(entry)
  const listed = isListedOrEscrowed(entry)
  const nonMarketLocked = isLockedForNonMarket(entry, worldTimeMs)
  const blockedByLock = listed || isLockedOnAnyPlatform(entry, worldTimeMs)
  const stickerSlots = stickerSlotsAllowed(entry)
  const stickerIneligible =
    stickerIneligibleReason(entry) ?? 'Only weapon skins can hold stickers'
  const instanceId = entry.instance_id ?? entry.id
  const instanceName = itemDisplayName({
    name: entry.name,
    base_name: entry.base_name,
    sku: entry.sku,
  })
  const stickerSignature = entry.stickers
    .map((sticker) => `${sticker.slot}:${sticker.sticker_sku}`)
    .join(',')
  const [scrapeTarget, setScrapeTarget] = useState<{
    slot: number
    sticker: AppliedSticker
  } | null>(null)
  const [scraping, setScraping] = useState(false)
  const [scrapeError, setScrapeError] = useState<string | null>(null)
  const [removedSlots, setRemovedSlots] = useState<Set<number>>(() => new Set())

  useResetOnChange(`${entry.kind}:${entry.id}:${stickerSignature}`, () => {
    setScrapeTarget(null)
    setScrapeError(null)
    setRemovedSlots(new Set())
  })

  const escrowed = listed
  const locked = nonMarketLocked
  const collateralBlockedReason =
    collateralStatus === 'pending'
      ? 'Checking credit collateral status… Scraping is disabled until verification completes.'
      : collateralStatus === 'error'
        ? 'Cannot verify collateral status right now. Scraping is disabled until credit collateral can be checked.'
        : isCollateral
          ? 'Scraping is unavailable while this instance is pledged as credit collateral.'
          : null
  const scrapeBlockedReason = escrowed
    ? 'Scraping is unavailable while this instance is listed or held in escrow.'
    : locked
      ? `Scraping is unavailable while this instance is ${inventoryLockStatusLabel(entry, worldTimeMs).toLowerCase()}.`
      : collateralBlockedReason
  const showCollateralRetry =
    collateralStatus === 'error' && !escrowed && !locked && onRetryCollateral != null
  const scrapeDisabled = scrapeBlockedReason != null || scraping

  const openScrape = (sticker: AppliedSticker) => {
    if (scrapeDisabled) {
      return
    }
    setScrapeError(null)
    setScrapeTarget({ slot: sticker.slot, sticker })
  }

  const closeScrape = () => {
    if (scraping) {
      return
    }
    setScrapeTarget(null)
    setScrapeError(null)
  }

  const resolveStickerName = (sku: string) =>
    resolvedStickerName(sku, entry.sticker_previews)
  const confirmScrape = async () => {
    if (!scrapeTarget || scrapeBlockedReason != null || scraping) {
      return
    }
    const { slot } = scrapeTarget
    const stickerName = resolveStickerName(scrapeTarget.sticker.sticker_sku)
    setScraping(true)
    setScrapeError(null)
    try {
      const result = await itemSystemsApi.stickerScrape(instanceId, { slot })
      setRemovedSlots((current) => new Set(current).add(slot))
      setScrapeTarget(null)
      onScraped?.(result)
      toast.success(
        `Scraped ${stickerName} from slot ${slot + 1} of ${instanceName}. No refund was issued and cost basis is unchanged.`,
        'Sticker scraped',
      )
      invalidateItemSystems(queryClient)
    } catch (error) {
      const message = stickerScrapeErrorMessage(error, {
        entry,
        stickerSku: scrapeTarget.sticker.sticker_sku,
        stickerName: resolveStickerName(scrapeTarget.sticker.sticker_sku),
        slot,
      })
      setScrapeError(message)
      toast.error(message, 'Sticker scrape failed')
      if (isStaleStickerScrapeError(error)) {
        void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
        void queryClient.invalidateQueries({ queryKey: queryKeys.credit })
      }
    } finally {
      setScraping(false)
    }
  }

  const targetStickerName = scrapeTarget
    ? resolveStickerName(scrapeTarget.sticker.sticker_sku)
    : 'sticker'
  const floats = floatView({
    floatless: entry.floatless,
    float_micro: entry.float_micro,
    float_percentile_bps: entry.float_percentile_bps,
    float_tier: entry.float_tier,
    float_badges: entry.float_badges,
  })

  return (
    <>
      <div className="space-y-3" data-testid="instance-overview">
        {nonTradable && (
          <p
            role="note"
            className="flex flex-wrap items-center gap-x-2 gap-y-1 rounded-card border border-line bg-bg/50 px-3 py-2 text-[11px] leading-relaxed text-text2"
          >
            <Badge tone="neutral" title={NON_TRADABLE_REASON}>
              {NOT_TRADABLE_LABEL}
            </Badge>
            <span>{NON_TRADABLE_REASON}</span>
          </p>
        )}
        <section className="rounded-card border border-line bg-bg/40 p-3">
          <h3 className="micro-label mb-2 text-text3">Metadata</h3>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-[11px] sm:grid-cols-3">
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Item</dt>
              <dd className="mt-0.5 truncate text-text2" title={entry.sku}>
                {itemDisplayName({
                  name: entry.name,
                  base_name: entry.base_name,
                  sku: entry.sku,
                  base_id: entry.base_id,
                })}
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Base item</dt>
              <dd className="mt-0.5 truncate text-text2" title={entry.base_id}>
                {entry.base_name || entry.name}
              </dd>
            </div>
            <details className="sm:col-span-3">
              <summary className="cursor-pointer text-[10px] tracking-wide text-text3 uppercase">
                Technical identifiers
              </summary>
              <dd className="num mt-0.5 break-all text-[10px] text-text3" title={`${entry.sku} · ${entry.base_id}`}>
                SKU {entry.sku} · Base {entry.base_id}
              </dd>
            </details>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Category</dt>
              <dd className="mt-0.5 text-text">{entry.category_name}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Rarity</dt>
              <dd className="mt-0.5 text-text">{entry.rarity_name}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Collection</dt>
              <dd className="mt-0.5 text-text2">{entry.collection_name ?? '—'}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Item type</dt>
              <dd className="mt-0.5 text-text2 capitalize">
                {entry.item_type ? humanizeKey(entry.item_type) : '—'}
                {entry.container_type ? ` · ${humanizeKey(entry.container_type)}` : ''}
              </dd>
            </div>
            {isInstance && (
              <>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Float</dt>
                  <dd className="num mt-0.5 text-text">
                    {floats.float_micro != null ? formatFloatMicro(floats.float_micro) : '—'}
                    <FloatBadges
                      badges={floats.float_badges}
                      tier={floats.float_tier}
                      testId="instance-float-badges"
                      className="mt-1"
                    />
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Wear / edition</dt>
                  <dd className="mt-0.5 text-text">
                    {[wearLabel(entry.wear), editionLabel(entry.edition)]
                      .filter(Boolean)
                      .join(' · ') || '—'}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Pattern</dt>
                  <dd className="mt-0.5 text-text2">
                    {floats.floatless ? '—' : entry.pattern_label ?? '—'}
                    {!floats.floatless && entry.pattern_tier
                      ? ` · ${humanizeKey(entry.pattern_tier)}`
                      : ''}
                  </dd>
                </div>
              </>
            )}
            {entry.is_container && (
              <>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Key required</dt>
                  <dd
                    className="num mt-0.5 text-text2"
                    title={entry.container_key_sku ?? undefined}
                  >
                    {entry.container_key_sku
                      ? entry.container_key_name || skuDisplayName(entry.container_key_sku)
                      : 'Keyless'}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Keys owned</dt>
                  <dd className="num mt-0.5 text-text2">{entry.container_keys_owned ?? 0}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Openable now</dt>
                  <dd className="num mt-0.5 text-text2">{entry.container_opens_available ?? 0}</dd>
                </div>
              </>
            )}
          </dl>
        </section>

        <section className="rounded-card border border-line bg-bg/40 p-3">
          <h3 className="micro-label mb-2 text-text3">Position &amp; ownership</h3>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-[11px] sm:grid-cols-3">
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Unit cost basis</dt>
              <dd className="num mt-0.5 text-text2">{formatUsd(entry.unit_cost_cents)}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Realized P&amp;L</dt>
              <dd
                className="num mt-0.5 text-text3"
                title="Recorded in the trade journal / portfolio ledger"
              >
                —
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Source</dt>
              <dd className="mt-0.5 text-text2">{sourceLabel(entry.source)}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Locker</dt>
              <dd className="mt-0.5 text-text2">{lockerName}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Acquired</dt>
              <dd className="num mt-0.5 text-text2">{formatWorldTime(entry.acquired_at_ms)}</dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Lock / status</dt>
              <dd
                className={cn(
                  'mt-0.5 inline-flex items-center gap-1',
                  blockedByLock ? 'text-warn' : 'text-profit',
                )}
              >
                <Clock3 className="size-3" aria-hidden />{' '}
                {inventoryLockStatusLabel(entry, worldTimeMs)}
              </dd>
            </div>
            {entry.provenance_premium_bps != null && entry.provenance_premium_bps > 0 && (
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">
                  Provenance premium
                </dt>
                <dd className="num mt-0.5 text-profit">
                  +{formatRateBps(entry.provenance_premium_bps)}
                </dd>
              </div>
            )}
          </dl>
          <p className="mt-2 text-[10px] leading-relaxed text-text3">
            Per-item realized P&amp;L is recorded on the portfolio ledger and trade journal when a
            sale settles. Market locks block Market actions only; Vault/Trade locks block
            Vault/Trade actions only. Listed rows stay in escrow until filled or cancelled.
            Sources: {SOURCE_LABELS[entry.source] ?? entry.source}.
          </p>
        </section>

        <section className="rounded-card border border-line bg-bg/40 p-3">
          <h3 className="micro-label mb-2 flex items-center gap-1.5 text-text3">
            <Tag className="size-3.5" aria-hidden /> Sticker slots
          </h3>
          {isInstance ? (
            stickerSlots > 0 ? (
              <>
                <div className="grid grid-cols-5 gap-2">
                  {Array.from({ length: stickerSlots }, (_, slot) => {
                    const sticker = removedSlots.has(slot)
                      ? undefined
                      : entry.stickers.find((item) => item.slot === slot)
                    const stickerName = sticker ? resolveStickerName(sticker.sticker_sku) : null
                    return (
                      <div
                        key={slot}
                        className={cn(
                          'flex min-h-[64px] flex-col items-center justify-center rounded-lg border px-1.5 py-2 text-center text-[10px]',
                          sticker
                            ? 'border-lavender/35 bg-lavender/[0.06] text-lavender'
                            : 'border-dashed border-line text-text3',
                        )}
                      >
                        <span className="micro-label text-micro text-text3">Slot {slot + 1}</span>
                        <span
                          className="mt-1 line-clamp-2 break-all"
                          title={stickerName ?? undefined}
                        >
                          {stickerName ?? 'Empty'}
                        </span>
                        {sticker && (
                          <>
                            <span className="num mt-0.5 text-micro text-text3">
                              basis {formatUsd(sticker.cost_basis_cents)}
                            </span>
                            <Button
                              variant="ghost"
                              size="xs"
                              className="mt-1.5 h-6 px-1.5 text-[10px] text-loss hover:bg-loss/10"
                              disabled={scrapeDisabled}
                              loading={scraping && scrapeTarget?.slot === sticker.slot}
                              onClick={() => openScrape(sticker)}
                              leftIcon={<Trash2 className="size-3" aria-hidden />}
                              aria-label={`Scrape ${stickerName} from slot ${slot + 1}`}
                              aria-describedby={scrapeBlockedReason ? blockedHintId : undefined}
                              title={
                                scrapeBlockedReason ??
                                `Scrape ${stickerName} from slot ${slot + 1}`
                              }
                            >
                              Scrape
                            </Button>
                          </>
                        )}
                      </div>
                    )
                  })}
                </div>
                {scrapeBlockedReason && entry.stickers.length > 0 && (
                  <div
                    id={blockedHintId}
                    className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-warn"
                  >
                    <span className="flex items-start gap-1.5">
                      <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                      {scrapeBlockedReason}
                    </span>
                    {showCollateralRetry && (
                      <Button
                        variant="ghost"
                        size="xs"
                        className="h-6 px-1.5 text-[11px] text-lavender"
                        onClick={onRetryCollateral}
                      >
                        Retry collateral check
                      </Button>
                    )}
                  </div>
                )}
              </>
            ) : (
              <p className="text-[11px] text-text3">{stickerIneligible}</p>
            )
          ) : (
            <p className="text-[11px] text-text3">
              Sticker slots apply to unique skin instances. Stackable items stay in stacks until
              used.
            </p>
          )}
        </section>
      </div>

      <ConfirmDialog
        open={scrapeTarget != null}
        onClose={closeScrape}
        onConfirm={() => void confirmScrape()}
        title={`Scrape ${targetStickerName}?`}
        description={
          scrapeTarget
            ? `Slot ${scrapeTarget.slot + 1} on ${instanceName} will be cleared permanently.`
            : undefined
        }
        confirmLabel="Scrape sticker"
        cancelLabel="Keep sticker"
        variant="danger"
        loading={scraping}
        disabled={scrapeBlockedReason != null || scraping}
      >
        {scrapeTarget && (
          <div className="rounded-card border border-loss/30 bg-loss/8 p-3 text-xs text-text2">
            <p className="flex items-start gap-2 font-semibold text-loss">
              <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
              This action is permanent and cannot be undone.
            </p>
            <ul className="mt-2 list-disc space-y-1 pl-5">
              <li>
                <strong className="text-text">{targetStickerName}</strong> is destroyed and removed
                from slot {scrapeTarget.slot + 1}.
              </li>
              <li>No sticker stack is returned and no cash is refunded.</li>
              <li>
                Cost basis is unchanged at {formatUsd(entry.cost_basis_cents)}.
              </li>
              <li>Collector uplift and estimated value may decrease.</li>
            </ul>
          </div>
        )}
        {scrapeError != null && (
          <p
            role="alert"
            className="mt-3 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
          >
            {scrapeError}
          </p>
        )}
      </ConfirmDialog>
    </>
  )
}
