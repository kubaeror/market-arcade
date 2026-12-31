import { ShieldCheck } from 'lucide-react'

import { certificateTierLabel } from '../../lib/vault'
import { NON_TRADABLE_REASON, NOT_TRADABLE_LABEL } from '../../lib/tradability'
import { lockAriaLabel, lockPrefixForItem } from '../../lib/locks'
import { Badge, RarityPill } from '../ui/Badge'
import { Drawer } from '../ui/Drawer'
import { FloatBadges } from '../ui/FloatBadges'
import { Tabs } from '../ui/Tabs'
import { InstanceOverviewTab } from './InstanceOverviewTab'
import { InstanceDetailActionsTab } from './InstanceDetailActionsTab'
import { InstanceDetailPedigreeTab } from './InstanceDetailPedigreeTab'
import { InstanceDetailSummary } from './InstanceDetailSummary'
import {
  useInstanceDetailDrawer,
  type DrawerTab,
  type InstanceDetailDrawerProps,
} from './useInstanceDetailDrawer'

export type { DrawerTab, InstanceDetailDrawerProps }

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
  const drawer = useInstanceDetailDrawer({ open, entry, worldTimeMs })
  const {
    tab,
    setTab,
    isInstance,
    instanceId,
    isStack,
    tradable,
    lockState,
    listed,
    vaultDisabledReason,
    marketDisabledReason,
    stickerEligible,
    freeSlots,
    collateralStatus,
    isCollateral,
    retryCollateralCheck,
    stackTrades,
    derived,
  } = drawer

  if (!entry || !derived) {
    return null
  }

  const locker = lockers.find((item) => item.id === entry.effective_locker_id)
  const { displayName, floats, variantLine, cert, stickerDisabledReason, certifyDisabledReason } =
    derived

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
        <InstanceDetailSummary
          entry={entry}
          isInstance={isInstance}
          isStack={isStack}
          tradable={tradable}
          derived={derived}
        />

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
          <InstanceDetailPedigreeTab
            entry={entry}
            isInstance={isInstance}
            instanceId={instanceId}
            trades={stackTrades.trades}
            loading={stackTrades.loading}
            error={stackTrades.error}
          />
        )}

        {tab === 'actions' && (
          <InstanceDetailActionsTab
            entry={entry}
            isInstance={isInstance}
            isStack={isStack}
            tradable={tradable}
            listed={listed}
            lockState={lockState}
            worldTimeMs={worldTimeMs}
            vaultDisabledReason={vaultDisabledReason}
            marketDisabledReason={marketDisabledReason}
            stickerDisabledReason={stickerDisabledReason}
            certifyDisabledReason={certifyDisabledReason}
            stickerEligible={stickerEligible}
            freeSlots={freeSlots}
            cert={cert}
            onSell={onSell}
            onMove={onMove}
            onApplySticker={onApplySticker}
            onCertify={onCertify}
            onClose={onClose}
          />
        )}
      </div>
    </Drawer>
  )
}
