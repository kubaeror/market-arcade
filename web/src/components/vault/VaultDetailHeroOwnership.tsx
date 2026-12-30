import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  Bell,
  BellRing,
  ExternalLink,
} from 'lucide-react'

import type { VaultItemDetail } from '../../api/types'
import { formatQty } from '../../lib/format'
import { intakeMeta } from '../../lib/vault'
import { Button } from '../ui/Button'

interface VaultDetailHeroOwnershipProps {
  detail: VaultItemDetail
  ownedUnits: number
  sellDisabledReason: string | null
  onOpenSell: () => void
  blocked: boolean
  tradable: boolean
  watchPending: boolean
  watched: boolean
  onNotifyWatch: () => void
  limited: boolean
}

export function VaultDetailHeroOwnership({
  detail,
  ownedUnits,
  sellDisabledReason,
  onOpenSell,
  blocked,
  tradable,
  watchPending,
  watched,
  onNotifyWatch,
  limited,
}: VaultDetailHeroOwnershipProps) {
  return (
    <>
      {ownedUnits > 0 && (
        <div className="mt-3 space-y-2 border-t border-line pt-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-micro text-text3">
              You own <span className="num font-semibold text-text">{formatQty(ownedUnits)}</span>{' '}
              unit{ownedUnits === 1 ? '' : 's'} of this SKU
            </span>
            {sellDisabledReason ? (
              <span title={sellDisabledReason}>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled
                  leftIcon={<ExternalLink className="size-3.5" />}
                >
                  Sell yours
                </Button>
              </span>
            ) : (
              <Button
                variant="secondary"
                size="sm"
                onClick={onOpenSell}
                leftIcon={<ExternalLink className="size-3.5" />}
              >
                Sell yours
              </Button>
            )}
            {sellDisabledReason && (
              <span className="text-micro text-warn">{sellDisabledReason}</span>
            )}
          </div>
          {blocked && tradable && (
            <div className="flex flex-wrap items-center gap-2 rounded-card border border-loss/25 bg-loss/[0.04] p-2.5 text-micro text-text2">
              <AlertTriangle className="size-3.5 shrink-0 text-loss" aria-hidden />
              <span>Intake FULL — sell elsewhere or get notified when Vault buys again:</span>
              <Link
                to={`/market/${encodeURIComponent(detail.sku)}?intent=sell`}
                className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline"
              >
                Sell on Market
              </Link>
              <Link
                to="/exchange?tab=lot-house"
                className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline"
              >
                Create bundle lot
              </Link>
              <button
                type="button"
                onClick={onNotifyWatch}
                disabled={watchPending || watched}
                className="inline-flex items-center gap-1 font-semibold text-lavender-dim hover:underline disabled:text-text3 disabled:no-underline"
              >
                {watched ? (
                  <>
                    <BellRing className="size-3" aria-hidden /> Watching intake
                  </>
                ) : (
                  <>
                    <Bell className="size-3" aria-hidden /> Notify me when Vault buys again
                  </>
                )}
              </button>
            </div>
          )}
        </div>
      )}

      {limited && (
        <p className="mt-2 flex items-start gap-1.5 text-micro text-warn">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          Intake is {intakeMeta(detail.intake_state).shortLabel} — buyback quotes are reduced and
          quota may be tighter than normal.
        </p>
      )}
    </>
  )
}
