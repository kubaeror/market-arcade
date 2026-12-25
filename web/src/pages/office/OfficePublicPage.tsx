import { useMemo } from 'react'
import { Link, useParams } from 'react-router-dom'
import { ArrowLeft, Briefcase, Edit3, ExternalLink, Users } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { difficultyLabel, printRoleLabel, venueLabel } from '../../lib/enumLabels'
import { formatUsd } from '../../lib/format'
import type { OfficeCatalogView, OfficeLayout } from '../../api/types'
import { useOffice, useOfficePublic, useVisitOffice } from '../../hooks/officeQueries'
import { usePublicProfile, useWorldStatus } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { OfficeGuestbook } from '../../components/office/OfficeGuestbook'
import { PrintTags } from '../../components/market/PrintTags'
import { OfficeScene } from '../../components/office/OfficeScene'
import { Avatar } from '../../components/ui/Avatar'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'

const EMPTY_CATALOG: OfficeCatalogView = {
  slots: { display: 12, wall: 4, desk_floor: 4 },
  themes: [],
  furniture: [],
  decor: [],
}

export function OfficePublicPage() {
  const { profileId } = useParams<{ profileId: string }>()
  const publicQuery = useOfficePublic(profileId)
  const profileQuery = usePublicProfile(profileId, true)
  const ownOffice = useOffice(true)
  const worldStatus = useWorldStatus()
  const visitMutation = useVisitOffice()
  const toast = useToast()

  const view = publicQuery.data
  const publicProfile = profileQuery.data
  const catalog = ownOffice.data?.office.catalog ?? EMPTY_CATALOG
  const displayItems = useMemo(() => view?.display_items ?? [], [view?.display_items])
  const displaySkus = useMemo(
    () => [...new Set(displayItems.map((item) => item.sku).filter(Boolean))],
    [displayItems],
  )
  const lookup = useSkuLookup(displaySkus)

  const layout = useMemo<OfficeLayout | null>(() => {
    if (!view) return null
    const slots = catalog.slots.display || 12
    return {
      theme: view.theme,
      furniture: view.furniture,
      wall: view.wall,
      floor: view.floor,
      trophies: view.trophies,
      display: Array.from({ length: Math.max(slots, 12) }, () => null),
    }
  }, [view, catalog.slots.display])

  if (publicQuery.isLoading && !view) {
    return (
      <PageShell width="public">
        <div role="status" aria-busy="true">
          <div className="panel-surface h-32 animate-pulse" aria-hidden />
          <Skeleton className="aspect-[16/9] w-full rounded-panel" />
          <span className="sr-only">Loading office…</span>
        </div>
      </PageShell>
    )
  }
  if (publicQuery.isError || !view || !layout) {
    return (
      <PageShell width="public">
        <ErrorState
          error={publicQuery.error ?? new Error('Office not found')}
          title="Office not found"
          onRetry={() => void publicQuery.refetch()}
        />
      </PageShell>
    )
  }

  const isOwn = worldStatus.data?.active_profile_id === view.profile_id
  const visit = () => {
    if (visitMutation.isPending || !view) return
    visitMutation.mutate(view.profile_id, {
      onSuccess: (data) => {
        toast.success(
          `You visited ${view.name}'s office. Total visits: ${data.visits}.`,
          'Office visit',
        )
      },
      onError: (err) => toast.error(errorMessage(err), 'Could not visit office'),
    })
  }

  return (
    <PageShell width="public">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-micro text-text3">
        <Link
          to="/portfolio?tab=leaderboard"
          className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender-dim"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Leaderboard
        </Link>
        <span aria-hidden>/</span>
        <Link to="/office" className="text-text2 transition-colors hover:text-lavender-dim">
          Office
        </Link>
        <span aria-hidden>/</span>
        <span>{view.name}</span>
      </nav>

      <PageHeader
        hero
        icon={<Briefcase className="size-5" aria-hidden />}
        eyebrow="Public office tour"
        title={`${view.name}'s office`}
        badges={
          <>
            <Avatar
              initials={view.avatar.initials}
              color={view.avatar.color}
              size="sm"
              label={`${view.name} avatar`}
            />
            <Badge tone="lavender">{view.theme_name || view.theme}</Badge>
            <Badge tone="info">
              <Users className="size-3" aria-hidden /> {view.visits} visit
              {view.visits === 1 ? '' : 's'}
            </Badge>
            <Badge tone="neutral">Public view · no balances or private inventory</Badge>
          </>
        }
        actions={
          <>
            {isOwn ? (
              <ButtonLink to="/office" variant="primary" size="sm" leftIcon={<Edit3 className="size-3.5" aria-hidden />}>
                Edit office
              </ButtonLink>
            ) : (
              <Button
                variant="primary"
                size="sm"
                onClick={visit}
                loading={visitMutation.isPending}
                leftIcon={<ExternalLink className="size-3.5" aria-hidden />}
              >
                Visit office
              </Button>
            )}
            <ButtonLink to="/office" variant="ghost" size="sm">
              My office
            </ButtonLink>
          </>
        }
      />

      {publicProfile && (
        <section
          className="panel-surface space-y-3 p-4"
          aria-label="Public trader profile"
          data-testid="public-profile-showcase"
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <p className="micro-label text-lavender-dim/80">Public trader profile</p>
              <div className="mt-1 flex flex-wrap items-center gap-1.5">
                {publicProfile.titles.length === 0 ? (
                  <span className="text-xs text-text3">No titles earned yet.</span>
                ) : (
                  publicProfile.titles.map((title) => (
                    <Badge key={title.id} tone="lavender" title={title.description}>
                      {title.name}
                    </Badge>
                  ))
                )}
              </div>
            </div>
            <div className="flex flex-wrap gap-1.5">
              <Badge tone="info">{difficultyLabel(publicProfile.difficulty)}</Badge>
              {publicProfile.division_name && (
                <Badge tone="neutral">{publicProfile.division_name}</Badge>
              )}
              {publicProfile.login_streak_days > 0 && (
                <Badge tone="profit">{publicProfile.login_streak_days}-day streak</Badge>
              )}
              <Badge tone="neutral">{publicProfile.achievements_count} achievements</Badge>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Net worth</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {formatUsd(publicProfile.net_worth_cents)}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Realized P&amp;L</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {formatUsd(publicProfile.realized_profit_cents)}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Showcase items</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {publicProfile.showcase.length}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Office visits</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {publicProfile.office_visits}
              </p>
            </div>
          </div>
          {publicProfile.recent_prints.length > 0 && (
            <div>
              <p className="micro-label mb-1.5 text-text3">Recent public prints</p>
              <ul className="divide-y divide-line/70 rounded-card border border-line bg-bg/30 text-micro">
                {publicProfile.recent_prints.slice(0, 5).map((print) => (
                  <li
                    key={print.tape_id}
                    className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5"
                  >
                    <span className="min-w-0 truncate text-text2">
                      <span className="font-medium text-text">{print.item_name}</span>
                      <span className="ml-1.5 inline-flex flex-wrap items-center gap-1 text-text3">
                        {printRoleLabel(print.role)} · {venueLabel(print.venue)}
                        <PrintTags side={print.side} relatedIds={print.related_ids} />
                      </span>
                    </span>
                    <span className="num text-text3">
                      {print.qty} ×{' '}
                      {formatUsd(print.unit_price_cents)}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </section>
      )}

      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_340px] lg:items-start">
        <div className="min-w-0 space-y-3">
          <div className="panel-surface p-3">
            <OfficeScene
              layout={layout}
              catalog={catalog}
              displayItems={displayItems}
              resolveDisplayImage={(item) => lookup.get(item.sku)?.image}
            />
            <p className="mt-2 px-1 text-micro leading-relaxed text-text3">
              Public office shows only cosmetic layout, showcased items, guestbook notes and visit
              count. Displayed inventory remains owned by {view.name} and is never locked by being
              on display.
            </p>
          </div>

          <section className="panel-surface overflow-hidden lg:hidden">
            <header className="border-b border-line px-4 py-3">
              <h2 className="font-display text-sm font-semibold text-text">Office contents</h2>
            </header>
            <ul className="divide-y divide-line/70 p-4 text-xs">
              <li className="flex justify-between gap-2 py-1.5">
                <span className="text-text3">Theme</span>
                <span className="text-text">{view.theme_name || view.theme}</span>
              </li>
              <li className="flex justify-between gap-2 py-1.5">
                <span className="text-text3">Wall pieces</span>
                <span className="text-text">{view.wall.filter(Boolean).length}</span>
              </li>
              <li className="flex justify-between gap-2 py-1.5">
                <span className="text-text3">Floor pieces</span>
                <span className="text-text">{view.floor.filter(Boolean).length}</span>
              </li>
              <li className="flex justify-between gap-2 py-1.5">
                <span className="text-text3">Trophies</span>
                <span className="text-text">{view.trophies.filter(Boolean).length}</span>
              </li>
              <li className="py-1.5">
                <p className="text-text3">Showcase</p>
                {displayItems.length === 0 ? (
                  <p className="mt-1 text-text2">No items displayed.</p>
                ) : (
                  <p className="mt-1 text-text2">
                    {displayItems.map((item) => item.name).join(', ')}
                  </p>
                )}
              </li>
            </ul>
          </section>
        </div>

        <OfficeGuestbook
          notes={view.guestbook}
          visits={view.visits}
          canRefresh={false}
        />
      </div>
    </PageShell>
  )
}
