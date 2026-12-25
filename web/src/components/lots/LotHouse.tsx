import { Suspense, useState } from 'react'
import { Building2, Gavel, History, Layers } from 'lucide-react'

import { useResetOnChange } from '../../hooks/useResetOnChange'
import { lazyNamed } from '../../lib/lazyNamed'
import { Panel } from '../ui/Card'
import { PageTabs } from '../ui/Tabs'
import { SectionSkeleton } from '../layout/RouteSkeleton'

const BundleLotsTab = lazyNamed<{
  profileId: string
  onOpenLot: (lotId: string) => void
}>(() => import('./BundleLotsTab'), 'BundleLotsTab')
const AuctionsTab = lazyNamed<{
  profileId: string
  vaultBalanceCents: number
  onOpenLot: (lotId: string) => void
  onOpenMyLots: () => void
}>(() => import('./AuctionsTab'), 'AuctionsTab')
const LiquidationTab = lazyNamed<{
  profileId: string
  onOpenLot: (lotId: string) => void
}>(() => import('./LiquidationTab'), 'LiquidationTab')
const MyLotsPanel = lazyNamed<{
  profileId: string
  onOpenLot: (lotId: string) => void
}>(() => import('./MyLotsPanel'), 'MyLotsPanel')
const LotDetailModal = lazyNamed<{
  lotId: string | null
  open: boolean
  profileId: string
  vaultBalanceCents: number
  onClose: () => void
}>(() => import('./LotDetailModal'), 'LotDetailModal')

export type LotTab = 'bundle' | 'auctions' | 'liquidation' | 'history'

export interface LotHouseProps {
  profileId: string
  vaultBalanceCents: number
  initialTab?: LotTab
}

export function LotHouse({
  profileId,
  vaultBalanceCents,
  initialTab = 'bundle',
}: LotHouseProps) {
  const [tab, setTab] = useState<LotTab>(initialTab)
  const [selectedLotId, setSelectedLotId] = useState<string | null>(null)

  useResetOnChange(initialTab, () => {
    setTab(initialTab)
  })

  const openLot = (lotId: string) => setSelectedLotId(lotId)

  const tabs = [
    { id: 'bundle' as const, label: 'Bundle Lots', count: undefined },
    { id: 'auctions' as const, label: 'Collector Auctions' },
    { id: 'liquidation' as const, label: 'Liquidation' },
    { id: 'history' as const, label: 'History' },
  ]

  return (
    <div className="space-y-4">
      <Panel
        headerVariant="feature"
        title="Lot House"
        subtitle="Escrowed whole-lot bundles, consigned Collector Auctions and failed-firm liquidations. All settlements use Vault Balance and print to the Global Tape."
        icon={<Gavel className="size-5" aria-hidden />}
        tone="lavender-dim"
        action={
          <div className="flex flex-wrap gap-2 text-micro text-text3">
            <span className="inline-flex items-center gap-1 rounded-full border border-line px-2 py-1">
              <Layers className="size-3 text-lavender" aria-hidden /> Bundle 3% commission
            </span>
            <span className="inline-flex items-center gap-1 rounded-full border border-line px-2 py-1">
              <Gavel className="size-3 text-lavender-dim" aria-hidden /> Auction $2 + 5%
            </span>
            <span className="inline-flex items-center gap-1 rounded-full border border-line px-2 py-1">
              <Building2 className="size-3 text-warn" aria-hidden /> Liquidation by trust
            </span>
          </div>
        }
      />

      <PageTabs
        items={tabs}
        value={tab}
        onChange={setTab}
        variant="underline"
        ariaLabel="Lot House sections"
      />

      <Suspense fallback={<SectionSkeleton label="Loading lots section…" />}>
        {tab === 'bundle' && (
          <BundleLotsTab
            profileId={profileId}
            onOpenLot={openLot}
          />
        )}
        {tab === 'auctions' && (
          <AuctionsTab
            profileId={profileId}
            vaultBalanceCents={vaultBalanceCents}
            onOpenLot={openLot}
            onOpenMyLots={() => setTab('history')}
          />
        )}
        {tab === 'liquidation' && (
          <LiquidationTab profileId={profileId} onOpenLot={openLot} />
        )}
        {tab === 'history' && <MyLotsPanel profileId={profileId} onOpenLot={openLot} />}
      </Suspense>

      <div className="flex items-center gap-2 text-micro text-text3">
        <History className="size-3" aria-hidden />
        Lot House history keeps settled, unsold and cancelled lots with fees, hammer prices and your bid outcomes.
      </div>

      {selectedLotId != null && (
        <Suspense fallback={null}>
          <LotDetailModal
            lotId={selectedLotId}
            open
            profileId={profileId}
            vaultBalanceCents={vaultBalanceCents}
            onClose={() => setSelectedLotId(null)}
          />
        </Suspense>
      )}
    </div>
  )
}
