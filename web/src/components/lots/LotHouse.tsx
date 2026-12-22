import { Suspense, useState } from 'react'
import { Building2, Gavel, History, Layers } from 'lucide-react'

import { useResetOnChange } from '../../hooks/useResetOnChange'
import { lazyNamed } from '../../lib/lazyNamed'
import { Tabs } from '../ui/Tabs'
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
      <div className="panel-surface flex flex-col gap-3 p-4 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex items-start gap-3">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim">
            <Gavel className="size-5" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-base font-semibold text-text">Lot House</h2>
            <p className="mt-0.5 max-w-2xl text-xs leading-relaxed text-text2">
              Escrowed whole-lot bundles, consigned Collector Auctions and failed-firm liquidations. All settlements
              use Vault Balance and print to the Global Tape.
            </p>
          </div>
        </div>
        <div className="flex flex-wrap gap-2 text-[10px] text-text3">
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
      </div>

      <Tabs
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

      <div className="flex items-center gap-2 text-[10px] text-text3">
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
