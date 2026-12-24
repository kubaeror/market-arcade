import { useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { KeyRound, Package, Search, Sparkles } from 'lucide-react'

import type { ContainerOpenRequest } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, pluralize } from '../../lib/format'
import {
  buildContainerOpenRequest,
  containerOpenMax,
  containerTypeLabel,
  type ContainerTile as ContainerTileModel,
} from '../../lib/containers'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { RarityBar } from '../ui/RarityBar'
import { Tooltip } from '../ui/Tooltip'

function TileAction({
  label,
  hint,
  disabled,
  onClick,
  icon,
  primary = false,
}: {
  label: string
  hint: string | null
  disabled: boolean
  onClick: () => void
  icon?: ReactNode
  primary?: boolean
}) {
  const button = (
    <Button
      variant={primary ? 'primary' : 'secondary'}
      size="sm"
      fullWidth
      disabled={disabled}
      onClick={onClick}
      leftIcon={icon}
    >
      {label}
    </Button>
  )
  if (disabled && hint) {
    return (
      <Tooltip content={hint}>
        <span className="block w-full">{button}</span>
      </Tooltip>
    )
  }
  return button
}

export interface ContainerServerLimits {
  maxBulkOpen: number
  maxOpens: number
}

export function ContainerTileCard({
  tile,
  onOpen,
  serverLimits,
}: {
  tile: ContainerTileModel
  onOpen: (request: ContainerOpenRequest) => void
  serverLimits?: ContainerServerLimits | null
}) {
  const localMax = containerOpenMax(
    tile.qty,
    tile.keysOwned,
    tile.requiresKey,
    serverLimits?.maxBulkOpen,
  )
  const maxOpens = serverLimits
    ? Math.min(localMax, Math.max(1, Math.floor(serverLimits.maxOpens)))
    : localMax
  const [qty, setQty] = useState(1)
  const effectiveQty = Math.min(Math.max(1, qty), Math.max(1, maxOpens))
  const displayName = itemDisplayName({ name: tile.name, sku: tile.sku, base_id: tile.containerId })
  const keyLabel = tile.keyName || tile.keySku
    ? itemDisplayName({ name: tile.keyName, sku: tile.keySku })
    : 'matching key'
  const missingKeys = tile.requiresKey && tile.keysOwned === 0
  const partialKeys = tile.requiresKey && tile.keysOwned > 0 && tile.keysOwned < tile.qty
  const canOpenAny = maxOpens >= 1
  const keysHref = `/vault?search=${encodeURIComponent(tile.keySku ?? keyLabel)}`
  const maxReason = !tile.requiresKey
    ? `No containers left in this stack.`
    : `Need ${tile.requiresKey ? 'containers and matching keys' : 'containers'} to open — you have ${pluralize(tile.qty, 'container')} and ${pluralize(tile.keysOwned, 'key')}.`
  const keylessReason = tile.requiresKey
    ? `This container requires ${keyLabel}. Buy keys in VAULT730 at normal price.`
    : 'No containers left to open.'

  return (
    <article
      className="group card-surface flex flex-col overflow-hidden p-2.5 transition-all duration-200 hover:-translate-y-0.5 hover:border-lavender/35 hover:shadow-pop"
      data-testid="container-tile"
      data-sku={tile.sku}
    >
      <div
        className="relative aspect-[4/3] overflow-hidden rounded-xl border border-line/80"
        style={{
          background: `radial-gradient(120% 100% at 50% 0%, ${tile.rarityColor}26 0%, #16141d 68%)`,
        }}
      >
        <div className="absolute inset-0 p-3 pt-6 pb-7">
          <ItemImage
            image={tile.image}
            alt={displayName}
            className="size-full"
            glowColor={tile.rarityColor}
          />
        </div>
        <span className="num pointer-events-none absolute top-2 left-2 z-20 rounded-md border border-lavender/45 bg-black/70 px-1.5 py-0.5 text-[11px] font-bold text-lavender backdrop-blur">
          ×{formatQty(tile.qty)}
        </span>
        <div className="pointer-events-none absolute top-2 right-2 z-20">
          <Badge tone={canOpenAny ? 'lavender' : 'loss'} className="backdrop-blur">
            <Package className="size-3" aria-hidden />
            {canOpenAny ? `Can open ${tile.opensAvailable}` : 'Cannot open'}
          </Badge>
        </div>
        <div className="pointer-events-none absolute inset-x-2 bottom-2 z-20 flex items-center justify-between gap-1">
          <RarityPill
            label={tile.rarityName}
            color={tile.rarityColor}
            className="max-w-[65%] truncate px-1.5 py-0 text-[9px]"
          />
          <span className="rounded-md border border-line bg-black/55 px-1.5 py-0.5 text-[9px] text-text2 backdrop-blur">
            {containerTypeLabel(tile.containerType)}
          </span>
        </div>
        <RarityBar color={tile.rarityColor} className="absolute inset-x-0 bottom-0 z-20" />
      </div>

      <div className="mt-2.5 flex min-h-0 flex-1 flex-col px-0.5">
        <h3 className="line-clamp-2 font-display text-[13px] leading-snug font-semibold text-text" title={displayName}>
          {displayName}
        </h3>
        <p className="mt-0.5 truncate text-[10px] text-text3">
          Stackable container · {containerTypeLabel(tile.containerType)}
        </p>

        <div className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1.5 rounded-lg border border-line/70 bg-bg/40 px-2.5 py-2 text-[10px]">
          <div>
            <p className="tracking-wide text-text3 uppercase">Containers</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{formatQty(tile.qty)}</p>
          </div>
          <div>
            <p className="tracking-wide text-text3 uppercase">
              {tile.requiresKey ? 'Matching keys' : 'Key requirement'}
            </p>
            <p
              className={cn(
                'num mt-0.5 text-xs font-semibold',
                tile.requiresKey
                  ? tile.keysOwned >= tile.qty
                    ? 'text-profit'
                    : tile.keysOwned > 0
                      ? 'text-warn'
                      : 'text-loss'
                  : 'text-lavender-dim',
              )}
            >
              {tile.requiresKey ? `${formatQty(tile.keysOwned)} owned` : 'Keyless'}
            </p>
          </div>
          <div>
            <p className="tracking-wide text-text3 uppercase">Openable now</p>
            <p className="num mt-0.5 text-xs font-semibold text-lavender">
              {formatQty(tile.opensAvailable)} / {formatQty(tile.qty)}
            </p>
          </div>
          <div>
            <p className="tracking-wide text-text3 uppercase">EV per open</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">
              {tile.evPerOpenCents != null ? formatUsd(tile.evPerOpenCents) : '—'}
            </p>
          </div>
        </div>

        {tile.requiresKey && (
          <div className="mt-2 space-y-1.5">
            <p className="flex items-start gap-1.5 text-[11px] text-text2">
              <KeyRound className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
              {missingKeys ? (
                <span>
                  Missing key · <span className="text-warn">{keyLabel}</span> needed to open these
                  containers.
                </span>
              ) : partialKeys ? (
                <span>
                  Have {formatQty(tile.keysOwned)} {keyLabel}
                  {tile.keysOwned === 1 ? '' : 's'} — can open {formatQty(tile.opensAvailable)} of{' '}
                  {formatQty(tile.qty)} now.
                </span>
              ) : (
                <span>
                  Have {formatQty(tile.keysOwned)} matching {keyLabel}
                  {tile.keysOwned === 1 ? '' : 's'} · unlocks all {formatQty(tile.qty)}.
                </span>
              )}
            </p>
            {(missingKeys || partialKeys) && (
              <Link
                to={keysHref}
                className="inline-flex h-8 items-center gap-1.5 rounded-[9px] border border-lavender-dim/40 bg-lavender-dim/8 px-3 text-xs font-medium text-lavender-dim hover:bg-lavender-dim/12"
              >
                <Search className="size-3.5" aria-hidden /> Find keys in VAULT730
              </Link>
            )}
          </div>
        )}

        {!tile.requiresKey && (
          <p className="mt-2 flex items-start gap-1.5 text-[11px] text-text2">
            <Sparkles className="mt-0.5 size-3.5 shrink-0 text-lavender-dim" aria-hidden />
            Keyless container — no key needed. Opens are bounded by owned quantity and bulk cap.
          </p>
        )}

        <div className="mt-3 flex-1" />

        {maxOpens > 1 && (
          <div className="mb-2 space-y-1.5 rounded-lg border border-line bg-bg/40 p-2">
            <div className="flex items-center justify-between text-[10px] text-text3">
              <span>Open quantity (1–{maxOpens})</span>
              <span className="num">
                {effectiveQty} of {formatQty(tile.opensAvailable)} possible
              </span>
            </div>
            <QuantityStepper
              value={effectiveQty}
              min={1}
              max={maxOpens}
              onChange={(next) => setQty(Math.min(Math.max(1, next), Math.max(1, maxOpens)))}
              label={`Open quantity for ${displayName}`}
              quickMax={false}
              showSlider={maxOpens > 5}
              presets={[10, 50, 100, 250, 500].filter((preset) => preset <= maxOpens)}
            />
          </div>
        )}

        <div className="grid grid-cols-2 gap-1.5">
          <TileAction
            label="Open 1"
            primary
            disabled={!canOpenAny}
            hint={!canOpenAny ? maxReason : null}
            onClick={() => onOpen(buildContainerOpenRequest(tile.sku, 'one', 1, maxOpens))}
          />
          <TileAction
            label="Open N"
            disabled={!canOpenAny}
            hint={
              !canOpenAny
                ? maxReason
                : `Open ${pluralize(effectiveQty, 'container')} bounded by ${maxOpens} per request (${tile.opensAvailable} openable now).`
            }
            onClick={() =>
              onOpen(buildContainerOpenRequest(tile.sku, 'n', effectiveQty, maxOpens))
            }
          />
          <TileAction
            label="Open all possible"
            disabled={!canOpenAny}
            hint={!canOpenAny ? maxReason : null}
            onClick={() => onOpen(buildContainerOpenRequest(tile.sku, 'all', 1, maxOpens))}
          />
          <TileAction
            label="Open keyless"
            disabled={tile.requiresKey || !canOpenAny}
            hint={tile.requiresKey ? keylessReason : !canOpenAny ? maxReason : null}
            onClick={() => onOpen(buildContainerOpenRequest(tile.sku, 'keyless', 1, maxOpens))}
          />
        </div>
        <p className="mt-1.5 text-[10px] text-text3">
          Opening is atomic · outcomes receive a lock · EV uses current FVM
        </p>
      </div>
    </article>
  )
}
