import { useMemo } from 'react'
import { RefreshCw } from 'lucide-react'

import { formatQty } from '../../lib/format'
import { useArmoryStatus } from '../../hooks/progressionQueries'
import { useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { ArmoryChallengesPanel } from '../../components/armory/ArmoryChallengesPanel'
import { ArmoryHistoryPanel } from '../../components/armory/ArmoryHistoryPanel'
import { ArmoryOffersGrid } from '../../components/armory/ArmoryOffersGrid'
import { ArmoryPassPanel } from '../../components/armory/ArmoryPassPanel'
import { RotationHero } from '../../components/armory/RotationHero'
import { Button } from '../../components/ui/Button'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'

export function ArmoryPage() {
  const statusQuery = useArmoryStatus()
  const meQuery = useMe()
  const worldNow = useWorldNow()
  const status = statusQuery.data
  const offers = useMemo(() => status?.offers ?? [], [status?.offers])
  const offerSkus = useMemo(() => offers.map((offer) => offer.sku), [offers])
  const lookup = useSkuLookup(offerSkus)

  if (statusQuery.isLoading && !status) {
    return (
      <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-5 lg:px-6">
        <div className="panel-surface h-64 animate-pulse" />
        <div className="panel-surface h-48 animate-pulse" />
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
          {Array.from({ length: 8 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      </div>
    )
  }
  if (statusQuery.isError && !status) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10">
        <ErrorState error={statusQuery.error} onRetry={() => void statusQuery.refetch()} />
      </div>
    )
  }
  if (!status) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10">
        <ErrorState
          error={new Error('Armory status unavailable')}
          onRetry={() => void statusQuery.refetch()}
        />
      </div>
    )
  }

  const vaultBalanceCents = meQuery.data?.balances.vault_cents ?? 0
  const xpPerCredit = status.passes.xp_per_credit ?? 100
  const creditsPerPass = status.passes.credits_per_pass ?? 40

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <RotationHero
        rotation={status.rotation}
        credits={status.credits}
        passes={status.passes}
        offerCount={status.offer_count || offers.length}
        previewLeadDays={status.preview_lead_days}
        worldTimeMs={worldNow}
      />

      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-[11px] leading-relaxed text-text3">
          Armory Credits come from active passes (1 credit per {formatQty(xpPerCredit)} XP, up to{' '}
          {formatQty(creditsPerPass)} credits per pass across quests, contracts, trades, openings, trade-ups and
          crafts) and Armory challenge rewards. Credits and passes never expire.
        </p>
        <div className="flex items-center gap-2">
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<RefreshCw className="size-3.5" />}
            onClick={() => void statusQuery.refetch()}
            loading={statusQuery.isFetching}
          >
            Refresh Armory
          </Button>
        </div>
      </div>

      <ArmoryPassPanel
        passes={status.passes}
        credits={status.credits}
        vaultBalanceCents={vaultBalanceCents}
      />

      <ArmoryOffersGrid
        offers={offers}
        credits={status.credits}
        lookup={lookup}
        previewLeadDays={status.preview_lead_days}
        refreshing={statusQuery.isFetching}
        onRefresh={() => void statusQuery.refetch()}
      />

      <ArmoryChallengesPanel />

      <ArmoryHistoryPanel />

      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 pb-2 text-[10px] text-text3">
        <span>
          Daily XP caps per event type:{' '}
          {Object.entries(status.xp_event_caps_per_day)
            .map(([event, cap]) => `${event} ${cap}`)
            .join(' · ') || 'standard caps'}
        </span>
        <span>Pass price and rewards follow the world config; all amounts are simulated.</span>
      </div>
    </div>
  )
}
