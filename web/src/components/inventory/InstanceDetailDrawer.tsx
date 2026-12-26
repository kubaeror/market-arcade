import { useState } from 'react'
import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  ArrowLeftRight,
  Award,
  ExternalLink,
  FolderInput,
  ShieldCheck,
  Store,
  Tag,
} from 'lucide-react'

import type { InventoryItem, StickerScrapeResultResponse } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useCreditSummary } from '../../hooks/creditQueries'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatDisplayText, floatView } from '../../lib/floatView'
import {
  formatRateBps,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
} from '../../lib/format'
import {
  isListedOrEscrowed,
  lockAriaLabel,
  lockBlockedReason,
  lockPrefixForItem,
  lockStateFor,
} from '../../lib/locks'
import { instanceDisplayName, itemDisplayName, stackDisplayName } from '../../lib/skuDisplay'
import { shortRef } from '../../lib/actorLabels'
import { certificateTierLabel } from '../../lib/vault'
import { NON_TRADABLE_REASON, NOT_TRADABLE_LABEL, isItemNonTradable } from '../../lib/tradability'
import {
  stickerIneligibleReason,
  stickerSlotsAllowed,
  stickerSlotsFree,
} from '../../lib/stickerSlots'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { Drawer } from '../ui/Drawer'
import { FloatBadges } from '../ui/FloatBadges'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { Tabs } from '../ui/Tabs'
import { Tooltip } from '../ui/Tooltip'
import { InstanceOverviewTab, type CollateralStatus } from './InstanceOverviewTab'
import { PedigreePanel, RecentTradesList } from './PedigreePanel'
import { useQuery } from '@tanstack/react-query'
import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'

type DrawerTab = 'overview' | 'pedigree' | 'actions'

export interface InstanceDetailDrawerProps {
  open: boolean
  entry: InventoryItem | null
  lockers: Array<{ id: string; name: string }>
  worldTimeMs: number
  onClose: () => void
  onSell: (entry: InventoryItem) => void
  onMove: (entry: InventoryItem) => void
  onApplySticker: (entry: InventoryItem) => void
  onCertify: (entry: InventoryItem) => void
  onStickerScraped?: (result: StickerScrapeResultResponse) => void
}

export function InstanceDetailDrawer({
  open,
  entry,
  lockers,
  worldTimeMs,
  onClose,
  onSell,
  onMove,
  onApplySticker,
  onCertify,
  onStickerScraped,
}: InstanceDetailDrawerProps) {
  const [tab, setTab] = useState<DrawerTab>('overview')
  const entryKey = entry ? `${entry.kind}:${entry.id}` : ''

  useResetOnChange(entryKey, () => {
    setTab('overview')
  })

  const isInstance = entry?.kind === 'instance'
  const instanceId = entry?.instance_id ?? (isInstance ? entry?.id : null) ?? ''
  const isStack = entry?.kind === 'stack'
  const tradable = entry ? !isItemNonTradable(entry) : true
  const lockState = lockStateFor(entry, worldTimeMs)
  const listed = isListedOrEscrowed(entry)
  const vaultDisabledReason = !tradable
    ? NON_TRADABLE_REASON
    : listed
      ? 'Listed in open order — cancel the order to unlock this item.'
      : lockState.nonMarket
        ? lockBlockedReason(entry, 'non_market', worldTimeMs)
        : null
  const marketDisabledReason = !tradable
    ? NON_TRADABLE_REASON
    : listed
      ? 'Listed in open order — cancel the order to unlock this item.'
      : lockState.market
        ? lockBlockedReason(entry, 'market', worldTimeMs)
        : null
  const stickerLockReason =
    listed
      ? 'Listed in open order'
      : lockState.nonMarket
        ? lockBlockedReason(entry, 'non_market', worldTimeMs)
        : null
  const stickerCount = entry?.stickers?.length ?? 0
  const stickerSlots = entry ? stickerSlotsAllowed(entry) : 0
  const stickerEligible = isInstance && stickerSlots > 0
  const freeSlots = entry ? stickerSlotsFree(entry) : 0
  const ineligibleStickerReason =
    isInstance && entry && stickerSlots <= 0
      ? stickerIneligibleReason(entry) ?? 'Only weapon skins can hold stickers'
      : null
  const needsCreditCheck = Boolean(open && isInstance && stickerCount > 0)
  const creditQuery = useCreditSummary(needsCreditCheck)
  const collateralStatus: CollateralStatus = !needsCreditCheck || creditQuery.data
    ? 'known'
    : creditQuery.isError
      ? 'error'
      : 'pending'
  const isCollateral = Boolean(
    creditQuery.data?.summary.collateral.some(
      (item) => item.kind === 'instance' && item.id === instanceId,
    ),
  )
  const retryCollateralCheck = () => {
    void creditQuery.refetch()
  }
  const stackTradesQuery = useQuery({
    queryKey: queryKeys.market.trades(entry?.sku ?? '', { limit: 8 }),
    queryFn: () => marketApi.trades(entry?.sku ?? '', { limit: 8 }),
    enabled: open && isStack && Boolean(entry?.sku) && tab === 'pedigree',
    staleTime: 5_000,
  })

  if (!entry) {
    return null
  }

  const locker = lockers.find((item) => item.id === entry.effective_locker_id)
  const displayName = itemDisplayName({ name: entry.name, base_name: entry.base_name, sku: entry.sku, base_id: entry.base_id })
  const floats = floatView({
    floatless: entry.floatless,
    float_micro: entry.float_micro,
    float_percentile_bps: entry.float_percentile_bps,
    float_tier: entry.float_tier,
    float_badges: entry.float_badges,
  })
  const floatText = floatDisplayText({
    floatless: floats.floatless,
    float_micro: floats.float_micro,
  })
  const variantLine = isInstance
    ? [
        wearLabel(entry.wear),
        editionLabel(entry.edition),
        floatText ? `float ${floatText}` : null,
      ]
        .filter(Boolean)
        .join(' · ')
    : `${entry.qty} in stack · ${entry.category_name}`
  const pnlPositive = entry.pnl_cents > 0
  const pnlNegative = entry.pnl_cents < 0
  const cert = entry.certificate ?? null
  const stickerDisabledReason = !isInstance
    ? 'Stickers can only be applied to unique skin instances.'
    : ineligibleStickerReason
      ? ineligibleStickerReason
      : stickerLockReason
        ? `Cannot apply stickers while ${stickerLockReason.toLowerCase()}.`
        : freeSlots <= 0
          ? `All ${stickerSlots} sticker slots are already filled. Scrape an applied sticker from Overview to free a slot (destroyed with no refund).`
          : null
  const certifyDisabledReason = !isInstance
    ? 'Curator Certification applies to unique skin instances only.'
    : !entry.provenance_eligible
      ? 'Only rare, high-value instances are eligible for Pedigree and certification.'
      : cert
        ? `Already certified · ${certificateTierLabel(cert.tier)} (${shortRef(cert.id)}).`
        : null

  return (
    <Drawer
      open={open}
      onClose={onClose}
      width="lg"
      title={
        <span className="flex flex-wrap items-center gap-2">
          {displayName}
          <RarityPill
            label={entry.rarity_name}
            color={entry.rarity_color}
            className="px-1.5 py-0 text-micro"
          />
        </span>
      }
      subtitle={
        <span className="inline-flex flex-wrap items-center gap-1.5">
          <span>{variantLine}</span>
          <FloatBadges
            badges={floats.float_badges}
            tier={floats.float_tier}
            testId="instance-drawer-float-badges"
          />
          {listed && <Badge tone="info" className="px-1.5 py-0 text-micro">Listed</Badge>}
          {!listed && lockState.any && (
            <Badge
              tone="warn"
              className="px-1.5 py-0 text-micro"
              title={lockAriaLabel(entry, worldTimeMs) ?? undefined}
            >
              {lockPrefixForItem(entry, worldTimeMs)}
            </Badge>
          )}
          {!tradable && (
            <Badge tone="neutral" className="px-1.5 py-0 text-micro" title={NON_TRADABLE_REASON}>
              {NOT_TRADABLE_LABEL}
            </Badge>
          )}
          {cert && (
            <Badge tone="profit" className="px-1.5 py-0 text-micro">
              <ShieldCheck className="size-2.5" aria-hidden /> {certificateTierLabel(cert.tier)}
            </Badge>
          )}
        </span>
      }
    >
      <div className="space-y-4">
        <div
          className="relative flex flex-col gap-3 overflow-hidden rounded-panel border border-line p-3 sm:flex-row sm:items-center"
          style={{
            background: `radial-gradient(80% 140% at 8% 0%, ${entry.rarity_color}20 0%, transparent 60%), var(--color-canvas)`,
          }}
        >
          <div
            className="relative flex h-28 w-full shrink-0 items-center justify-center overflow-hidden rounded-xl border border-line sm:w-36"
            style={{
              background: `radial-gradient(100% 100% at 50% 0%, ${entry.rarity_color}26, var(--color-hero-to) 72%)`,
            }}
          >
            <ItemImage
              image={entry.image}
              alt={displayName}
              className="size-full p-2"
              glowColor={entry.rarity_color}
            />
            {isStack && (
              <span className="num absolute top-1.5 right-1.5 rounded-md border border-lavender/45 bg-black/70 px-1.5 py-0.5 text-micro font-bold text-lavender">
                ×{entry.qty}
              </span>
            )}
            <RarityBar color={entry.rarity_color} className="absolute inset-x-0 bottom-0" />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge tone="neutral">{entry.category_name}</Badge>
              <Badge tone={entry.provenance_eligible ? 'info' : 'neutral'}>
                <ShieldCheck className="size-3" aria-hidden />
                {entry.provenance_eligible ? 'Pedigree eligible' : 'Standard item'}
              </Badge>
              {cert && (
                <Badge tone="profit">
                  <Award className="size-3" aria-hidden /> {certificateTierLabel(cert.tier)}
                </Badge>
              )}
              {!tradable && (
                <Badge tone="neutral" title={NON_TRADABLE_REASON}>
                  {NOT_TRADABLE_LABEL}
                </Badge>
              )}
              {entry.is_container && (
                <Badge tone="lavender">Container</Badge>
              )}
            </div>
            <p className="mt-1.5 text-micro text-text3">
              {isInstance
                ? `${editionLabel(entry.edition) ?? 'Unique instance'} · ${instanceDisplayName(entry.instance_id ?? entry.id)}`
                : `${stackDisplayName(entry.stack_id ?? entry.id)} · ${entry.qty} unit${entry.qty === 1 ? '' : 's'}`}
            </p>
            <div className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1.5 text-micro sm:grid-cols-4">
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">Unit FVM</p>
                <p className="num text-text">{formatUsd(entry.unit_value_cents)}</p>
              </div>
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">Total value</p>
                <p className="num font-semibold text-text">{formatUsd(entry.value_cents)}</p>
              </div>
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">Cost basis</p>
                <p className="num text-text2">{formatUsd(entry.cost_basis_cents)}</p>
              </div>
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">Unrealized P&amp;L</p>
                <p
                  className={cn(
                    'num font-semibold',
                    pnlPositive ? 'text-profit' : pnlNegative ? 'text-loss' : 'text-text2',
                  )}
                >
                  {formatSignedUsd(entry.pnl_cents)}
                </p>
              </div>
            </div>
          </div>
        </div>

        <Tabs
          ariaLabel="Instance details"
          variant="pills"
          value={tab}
          onChange={(value) => setTab(value as DrawerTab)}
          items={[
            { id: 'overview', label: 'Overview' },
            { id: 'pedigree', label: 'Pedigree' },
            { id: 'actions', label: 'Actions' },
          ]}
        />

        {tab === 'overview' && (
          <InstanceOverviewTab
            entry={entry}
            lockerName={locker?.name ?? 'Main Shelf'}
            worldTimeMs={worldTimeMs}
            isCollateral={isCollateral}
            collateralStatus={collateralStatus}
            onRetryCollateral={retryCollateralCheck}
            onScraped={onStickerScraped}
          />
        )}

        {tab === 'pedigree' && (
          <div data-testid="instance-pedigree-tab">
            {isInstance && instanceId ? (
              <PedigreePanel instanceId={instanceId} sku={entry.sku} />
            ) : (
              <div className="space-y-4">
                <div className="rounded-card border border-line bg-bg/45 p-4">
                  <h3 className="font-display text-sm font-semibold text-text">
                    Not eligible for Pedigree
                  </h3>
                  <p className="mt-1 text-xs leading-relaxed text-text2">
                    Stacks (stickers, cases, keys and collectibles) do not carry Pedigree timelines or
                    curator certificates. Their SKU history is visible on the Global Tape.
                  </p>
                  <Link
                    to={`/tape?sku=${encodeURIComponent(entry.sku)}`}
                    className="mt-2 inline-flex items-center gap-1 text-xs font-semibold text-lavender-dim hover:underline"
                  >
                    Open SKU on Global Tape <ExternalLink className="size-3" aria-hidden />
                  </Link>
                </div>
                <div>
                  <h4 className="micro-label mb-2 text-text3">Recent public trades</h4>
                  <RecentTradesList
                    trades={stackTradesQuery.data?.items}
                    loading={stackTradesQuery.isLoading}
                    error={stackTradesQuery.isError ? stackTradesQuery.error : undefined}
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {tab === 'actions' && (
          <div className="space-y-4" data-testid="instance-actions-tab">
            <section className="rounded-card border border-line bg-bg/40 p-3">
              <h3 className="micro-label mb-2 text-text3">Sell &amp; trade</h3>
              <div className="flex flex-wrap items-center gap-2">
                {vaultDisabledReason ? (
                  <Tooltip content={vaultDisabledReason}>
                    <span>
                      <Button variant="primary" size="sm" disabled>
                        Sell to VAULT730
                      </Button>
                    </span>
                  </Tooltip>
                ) : (
                  <Button variant="primary" size="sm" onClick={() => onSell(entry)}>
                    Sell to VAULT730
                  </Button>
                )}
                {marketDisabledReason ? (
                  <Tooltip content={marketDisabledReason}>
                    <span>
                      <Button variant="secondary" size="sm" disabled leftIcon={<Store className="size-3.5" />}>
                        List on Market
                      </Button>
                    </span>
                  </Tooltip>
                ) : (
                  <Link
                    to={`/market/${encodeURIComponent(entry.sku)}?intent=sell`}
                    onClick={onClose}
                    className={buttonClasses('secondary', 'sm')}
                  >
                    <Store className="size-3.5" aria-hidden /> List on Market
                  </Link>
                )}
                {vaultDisabledReason ? (
                  <Tooltip content={vaultDisabledReason}>
                    <span>
                      <Button variant="secondary" size="sm" disabled leftIcon={<ArrowLeftRight className="size-3.5" />}>
                        Exchange
                      </Button>
                    </span>
                  </Tooltip>
                ) : (
                  <Link
                    to={`/exchange?give=${encodeURIComponent(`${entry.kind}:${entry.id}`)}`}
                    onClick={onClose}
                    className={buttonClasses('secondary', 'sm')}
                  >
                    <ArrowLeftRight className="size-3.5" aria-hidden /> Exchange
                  </Link>
                )}
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => onMove(entry)}
                  leftIcon={<FolderInput className="size-3.5" />}
                >
                  Move to locker
                </Button>
              </div>
              {!tradable && (
                <p role="note" className="mt-2 flex items-start gap-1.5 text-micro text-text2">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
                  {NON_TRADABLE_REASON} Moving to a locker stays available
                  {isInstance ? '.' : '; stickers and certification apply to unique instances only.'}
                </p>
              )}
              {tradable && listed && (
                <p className="mt-2 flex items-start gap-1.5 text-micro text-warn">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                  Listed in open order — cancel the order to free this item for trading.
                </p>
              )}
              {tradable && !listed && lockState.market && (
                <p className="mt-2 flex items-start gap-1.5 text-micro text-warn">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                  {lockBlockedReason(entry, 'market', worldTimeMs)} — Market actions unlock when the
                  Market lock expires; Vault/Trade actions remain available.
                </p>
              )}
              {tradable && !listed && lockState.nonMarket && (
                <p className="mt-2 flex items-start gap-1.5 text-micro text-warn">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                  {lockBlockedReason(entry, 'non_market', worldTimeMs)} — Vault/Trade actions unlock
                  when the lock expires; Market actions remain available.
                </p>
              )}
              {isStack && tradable && (
                <p className="mt-2 text-micro text-text3">
                  Stack sales support partial quantities ({entry.qty} available) in the sell modal.
                </p>
              )}
            </section>

            <section className="rounded-card border border-line bg-bg/40 p-3">
              <h3 className="micro-label mb-2 text-text3">Craft &amp; curation</h3>
              <div className="flex flex-wrap items-center gap-2">
                {stickerDisabledReason ? (
                  <Tooltip content={stickerDisabledReason}>
                    <span>
                      <Button variant="secondary" size="sm" disabled leftIcon={<Tag className="size-3.5" />}>
                        Apply sticker{stickerEligible ? ` (${freeSlots} free)` : ''}
                      </Button>
                    </span>
                  </Tooltip>
                ) : (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => onApplySticker(entry)}
                    leftIcon={<Tag className="size-3.5" />}
                  >
                    Apply sticker ({freeSlots} free)
                  </Button>
                )}
                {certifyDisabledReason ? (
                  <Tooltip content={certifyDisabledReason}>
                    <span>
                      <Button variant="secondary" size="sm" disabled leftIcon={<Award className="size-3.5" />}>
                        Curator Certification
                      </Button>
                    </span>
                  </Tooltip>
                ) : (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => onCertify(entry)}
                    leftIcon={<Award className="size-3.5" />}
                  >
                    Curator Certification
                  </Button>
                )}
              </div>
              {stickerDisabledReason && (
                <p className="mt-2 text-micro text-text3">{stickerDisabledReason}</p>
              )}
              {certifyDisabledReason && (
                <p className="mt-1 text-micro text-text3">{certifyDisabledReason}</p>
              )}
              {cert && (
                <p className="num mt-2 text-micro text-profit">
                  Certificate <span title={cert.id}>{shortRef(cert.id)}</span> ·{' '}
                  {certificateTierLabel(cert.tier)} · +
                  {formatRateBps(cert.premium_bps)} premium · certified{' '}
                  {formatWorldTime(cert.certified_at_ms)}
                </p>
              )}
            </section>
          </div>
        )}
      </div>
    </Drawer>
  )
}