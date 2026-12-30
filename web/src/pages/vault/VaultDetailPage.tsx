import { isApiError } from '../../api/client'
import { PageShell } from '../../components/layout/PageShell'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { Panel } from '../../components/ui/Card'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { VaultBuyNowModal } from '../../components/vault/VaultBuyNowModal'
import { SellToVaultModal } from '../../components/vault/SellToVaultModal'
import { VaultDetailContent } from './VaultDetailContent'
import { useVaultDetailPage } from './useVaultDetailPage'

export function VaultDetailPage() {
  const page = useVaultDetailPage()
  const { detailQuery, detail } = page

  if (detailQuery.isLoading && !detail) {
    return (
      <PageShell width="wide">
        <Skeleton className="h-4 w-48" />
        <div className="panel-surface grid gap-6 p-5 md:grid-cols-[300px_1fr]">
          <Skeleton className="aspect-square w-full rounded-xl" />
          <div className="space-y-3">
            <Skeleton className="h-5 w-40" />
            <Skeleton className="h-9 w-2/3" />
            <Skeleton className="h-4 w-1/2" />
            <Skeleton className="mt-6 h-10 w-56" />
          </div>
        </div>
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_360px]">
          <Panel title="Loading price history">
            <Skeleton className="h-[240px] w-full" />
          </Panel>
          <Panel title="Loading intake">
            <SkeletonRows rows={6} label="Loading VAULT730 item detail…" />
          </Panel>
        </div>
      </PageShell>
    )
  }

  if (detailQuery.isError || !detail) {
    const errorCode =
      isApiError(detailQuery.error) ? detailQuery.error.code : null
    const notFound = errorCode === 'sku_not_found'
    const notTradable = errorCode === 'item_not_tradable'
    return (
      <PageShell width="wide">
        {notFound || notTradable ? (
          <EmptyState
            title={
              notTradable
                ? 'This item is not available in VAULT730'
                : 'SKU not found on the VAULT730 shelf'
            }
            description={
              notTradable
                ? 'This SKU is not part of the VAULT730 retail or trading catalog.'
                : "That SKU does not exist in this world's catalog. It may have been mistyped or belong to a newer catalog version."
            }
            action={
              <ButtonLink to="/vault" variant="primary" size="sm">
                Back to VAULT730
              </ButtonLink>
            }
          />
        ) : (
          <ErrorState
            error={detailQuery.error}
            title="Could not load VAULT730 item detail"
            onRetry={() => void detailQuery.refetch()}
          />
        )}
      </PageShell>
    )
  }

  return (
    <PageShell width="wide">
      <VaultDetailContent page={page} detail={detail} />

      <VaultBuyNowModal
        open={page.buyTarget != null}
        target={page.buyTarget}
        onClose={page.closeBuyNow}
      />
      <SellToVaultModal
        open={page.sellOpen}
        onClose={page.closeSell}
        candidates={page.sellCandidates}
        initialSelection={page.sellableCandidates.map((candidate) => ({
          key: candidate.key,
          qty: candidate.available,
        }))}
        tierMultiplierBps={detail.quote.tier_multiplier_bps}
        reserveMultiplierBps={detail.quote.reserve_multiplier_bps}
        bidLevels={detail.bid_levels}
        offerGeneration={detail.offer_generation}
        offerExpiresAtMs={detail.offer_expires_at_ms}
        worldTimeMs={page.worldTimeMs}
      />
    </PageShell>
  )
}
