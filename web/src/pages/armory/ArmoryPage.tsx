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
import { PageShell } from '../../components/layout/PageShell'
import { Button } from '../../components/ui/Button'
import { SkeletonGrid } from '../../components/ui/Skeleton'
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
      <PageShell width="wide">
        <div className="panel-surface h-56 animate-pulse" aria-hidden />
        <SkeletonGrid label="Loading Armory…" count={8} />
      </PageShell>
    )
  }
  if (statusQuery.isError && !status) {
    return (
      <PageShell width="wide">
        <ErrorState error={statusQuery.error} onRetry={() => void statusQuery.refetch()} />
      </PageShell>
    )
  }
  if (!status) {
    return (
      <PageShell width="wide">
        <ErrorState
          error={new Error('Armory status unavailable')}
          onRetry={() => void statusQuery.refetch()}
        />
      </PageShell>
    )
  }

  const vaultBalanceCents = meQuery.data?.balances.vault_cents ?? 0
  const xpPerCredit = status.passes.xp_per_credit ?? 100
  const creditsPerPass = status.passes.credits_per_pass ?? 40

  return (
    <PageShell width="wide">
      <RotationHero
        rotation={status.rotation}
        credits={status.credits}
        passes={status.passes}
        offerCount={status.offer_count || offers.length}
        previewLeadDays={status.preview_lead_days}
        worldTimeMs={worldNow}
      />

      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-micro leading-relaxed text-text3">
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

      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 pb-2 text-micro text-text3">
        <span>
          Daily XP caps per event type:{' '}
          {Object.entries(status.xp_event_caps_per_day)
            .map(([event, cap]) => `${event} ${cap}`)
            .join(' · ') || 'standard caps'}
        </span>
        <span>Pass price and rewards follow the world config; all amounts are simulated.</span>
      </div>
    </PageShell>
  )
}
