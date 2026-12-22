import { useMemo } from 'react'
import { Link, useParams } from 'react-router-dom'
import { ArrowLeft, Briefcase, Edit3, ExternalLink, Users } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { OfficeCatalogView, OfficeLayout } from '../../api/types'
import { useOffice, useOfficePublic, useVisitOffice } from '../../hooks/officeQueries'
import { usePublicProfile, useWorldStatus } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { OfficeGuestbook } from '../../components/office/OfficeGuestbook'
import { OfficeScene } from '../../components/office/OfficeScene'
import { Avatar } from '../../components/ui/Avatar'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { buttonClasses } from '../../components/ui/buttonClasses'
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
      <div className="mx-auto max-w-[1200px] space-y-4 px-4 py-5 lg:px-6">
        <div className="panel-surface h-32 animate-pulse" />
        <Skeleton className="aspect-[16/9] w-full rounded-panel" />
      </div>
    )
  }
  if (publicQuery.isError || !view || !layout) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10 lg:px-6">
        <ErrorState
          error={publicQuery.error ?? new Error('Office not found')}
          title="Office not found"
          onRetry={() => void publicQuery.refetch()}
        />
      </div>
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
    <div className="mx-auto max-w-[1200px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-[11px] text-text3">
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

      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(128,108,245,0.13), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(183,167,255,0.1), transparent 62%)',
          }}
        />
        <div className="relative flex flex-wrap items-center justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-center gap-3.5">
            <Avatar
              initials={view.avatar.initials}
              color={view.avatar.color}
              size="lg"
              label={`${view.name} avatar`}
            />
            <div>
              <p className="micro-label flex items-center gap-1.5 text-lavender/80">
                <Briefcase className="size-3.5" aria-hidden /> Public office tour
              </p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                {view.name}&apos;s office
              </h1>
              <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                <Badge tone="lavender">{view.theme_name || view.theme}</Badge>
                <Badge tone="lavender-dim">
                  <Users className="size-3" aria-hidden /> {view.visits} visit
                  {view.visits === 1 ? '' : 's'}
                </Badge>
                <Badge tone="neutral">Public view · no balances or private inventory</Badge>
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {isOwn ? (
              <Link to="/office" className={buttonClasses('primary', 'sm')}>
                <Edit3 className="size-3.5" aria-hidden /> Edit office
              </Link>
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
            <Link to="/office" className={buttonClasses('ghost', 'sm')}>
              My office
            </Link>
          </div>
        </div>
      </section>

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
              <Badge tone="lavender-dim">{publicProfile.difficulty}</Badge>
              {publicProfile.division_name && (
                <Badge tone="neutral">{publicProfile.division_name}</Badge>
              )}
              {publicProfile.login_streak_days > 0 && (
                <Badge tone="mint">{publicProfile.login_streak_days}-day streak</Badge>
              )}
              <Badge tone="neutral">{publicProfile.achievements_count} achievements</Badge>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Net worth</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {new Intl.NumberFormat('en-US', {
                  style: 'currency',
                  currency: 'USD',
                }).format(publicProfile.net_worth_cents / 100)}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Realized P/L</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {new Intl.NumberFormat('en-US', {
                  style: 'currency',
                  currency: 'USD',
                }).format(publicProfile.realized_profit_cents / 100)}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Showcase items</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {publicProfile.showcase.length}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Office visits</p>
              <p className="num mt-0.5 text-sm font-semibold text-text">
                {publicProfile.office_visits}
              </p>
            </div>
          </div>
          {publicProfile.recent_prints.length > 0 && (
            <div>
              <p className="micro-label mb-1.5 text-text3">Recent public prints</p>
              <ul className="divide-y divide-line/70 rounded-card border border-line bg-bg/30 text-[11px]">
                {publicProfile.recent_prints.slice(0, 5).map((print) => (
                  <li
                    key={print.tape_id}
                    className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5"
                  >
                    <span className="min-w-0 truncate text-text2">
                      <span className="font-medium text-text">{print.item_name}</span>
                      <span className="ml-1.5 text-text3">
                        {print.role} · {print.venue.replace(/_/g, ' ')}
                      </span>
                    </span>
                    <span className="num text-text3">
                      {print.qty} ×{' '}
                      {new Intl.NumberFormat('en-US', {
                        style: 'currency',
                        currency: 'USD',
                      }).format(print.unit_price_cents / 100)}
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
            <p className="mt-2 px-1 text-[10px] leading-relaxed text-text3">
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
    </div>
  )
}
