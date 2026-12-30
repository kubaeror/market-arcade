import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  ArrowLeftRight,
  Award,
  FolderInput,
  Store,
  Tag,
} from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { lockBlockedReason } from '../../lib/locks'
import { formatRateBps, formatWorldTime } from '../../lib/format'
import { shortRef } from '../../lib/actorLabels'
import { certificateTierLabel } from '../../lib/vault'
import { NON_TRADABLE_REASON } from '../../lib/tradability'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { Tooltip } from '../ui/Tooltip'
import type { InstanceDetailDerived, InstanceLockState } from './useInstanceDetailDrawer'

export function InstanceDetailActionsTab({
  entry,
  isInstance,
  isStack,
  tradable,
  listed,
  lockState,
  worldTimeMs,
  vaultDisabledReason,
  marketDisabledReason,
  stickerDisabledReason,
  certifyDisabledReason,
  stickerEligible,
  freeSlots,
  cert,
  onSell,
  onMove,
  onApplySticker,
  onCertify,
  onClose,
}: {
  entry: InventoryItem
  isInstance: boolean
  isStack: boolean
  tradable: boolean
  listed: boolean
  lockState: InstanceLockState
  worldTimeMs: number
  vaultDisabledReason: string | null
  marketDisabledReason: string | null
  stickerDisabledReason: string | null
  certifyDisabledReason: string | null
  stickerEligible: boolean
  freeSlots: number
  cert: InstanceDetailDerived['cert']
  onSell: (entry: InventoryItem) => void
  onMove: (entry: InventoryItem) => void
  onApplySticker: (entry: InventoryItem) => void
  onCertify: (entry: InventoryItem) => void
  onClose: () => void
}) {
  return (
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
  )
}
