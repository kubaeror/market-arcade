import { useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'

import { errorMessage, isApiError } from '../../api/client'
import type {
  ActiveProfileSummary,
  CampaignItemView,
  DealSectionView,
  ProfileSummary,
  SelectSessionResponse,
} from '../../api/types'
import {
  useBootstrap,
  useCreateProfile,
  useLeaveSession,
  useProfiles,
  useSelectSession,
} from '../../hooks/queries'
import { useVaultCampaigns, useVaultDeals } from '../../hooks/vaultQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { formatUsd } from '../../lib/format'
import { removeString, writeString } from '../../lib/storage'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { CampaignCarousel, type FallbackHeroSlide } from '../../components/storefront/CampaignCarousel'
import { DealRow } from '../../components/storefront/DealRow'
import { NewProfileModal, type NewProfilePayload } from './NewProfileModal'
import { OperatorKeyModal } from './OperatorKeyModal'
import { SwitchProfileModal } from './SwitchProfileModal'
import { LandingHeader } from './landing/LandingHeader'
import { LandingSearch } from './landing/LandingSearch'
import { TraderPickerSection } from './TraderPickerSection'

const PENDING_PATH_KEY = 'vault_pending_path'

function scrollToSection(id: string) {
  const node = document.getElementById(id)
  if (!node) {
    return
  }
  const reduced =
    typeof window !== 'undefined' &&
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
  node.scrollIntoView({ behavior: reduced ? 'auto' : 'smooth', block: 'start' })
}

export function ProfilePickerPage() {
  const navigate = useNavigate()
  const toast = useToast()
  const bootstrap = useBootstrap()
  const profiles = useProfiles()
  const selectSession = useSelectSession()
  const createProfile = useCreateProfile()
  const leaveSession = useLeaveSession()
  const campaignsQuery = useVaultCampaigns()
  const dealsQuery = useVaultDeals(8)
  const worldTime = useWorldNow()

  const [pendingId, setPendingId] = useState<string | null>(null)
  const [playError, setPlayError] = useState<unknown>(null)
  const [newOpen, setNewOpen] = useState(false)
  const [switchState, setSwitchState] = useState<{
    target: ProfileSummary
    active: ActiveProfileSummary | null
    error: string | null
  } | null>(null)
  const [operatorOpen, setOperatorOpen] = useState(false)

  const activeSession = profiles.data
    ? profiles.data.active_session
    : (bootstrap.data?.active_session ?? null)
  const profileItems = useMemo(() => profiles.data?.items ?? [], [profiles.data?.items])

  const activeProfileSummary = useMemo<ActiveProfileSummary | null>(() => {
    if (!activeSession) {
      return null
    }
    const match = profileItems.find((profile) => profile.id === activeSession.profile_id)
    if (match) {
      return { id: match.id, name: match.name, avatar: match.avatar, difficulty: match.difficulty }
    }
    return {
      id: activeSession.profile_id,
      name: activeSession.profile_name,
      avatar: { initials: activeSession.profile_name.slice(0, 2).toUpperCase(), color: '#6b4fbb' },
      difficulty: 'standard',
    }
  }, [activeSession, profileItems])

  /** Routes to a target now when a session is live; otherwise queues it for the picked trader. */
  const goTarget = (link: string) => {
    if (activeSession) {
      navigate(link)
      return
    }
    writeString(PENDING_PATH_KEY, link, 'session')
    if (profileItems.length === 0) {
      setNewOpen(true)
    } else {
      scrollToSection('profiles')
      toast.info('Pick a trader to continue to that deal.', 'Choose a trader')
    }
  }

  const onSelectSuccess = (data: SelectSessionResponse) => {
    setPendingId(null)
    setSwitchState(null)
    setPlayError(null)
    const profileId = data.profile.id
    // A select response always includes a zero-tick offline summary; only flag
    // the Offline Report when catch-up actually replayed ticks (or is deferred)
    // so a first visit never stacks the report on top of the onboarding modal.
    const replayedTicks = data.offline_report?.ticks ?? 0
    if (data.offline_report_pending) {
      writeString(`vault_report_pending_${profileId}`, 'pending', 'session')
    } else if (replayedTicks > 0) {
      writeString(`vault_report_pending_${profileId}`, 'ready', 'session')
    } else {
      removeString(`vault_report_pending_${profileId}`, 'session')
    }
    const pendingPath = window.sessionStorage.getItem(PENDING_PATH_KEY)
    if (pendingPath) {
      window.sessionStorage.removeItem(PENDING_PATH_KEY)
      navigate(pendingPath)
    } else {
      navigate('/market')
    }
  }

  const selectErr = (error: unknown, target: ProfileSummary, isSwitch: boolean) => {
    setPendingId(null)
    if (isApiError(error) && error.code === 'session_active') {
      const activeFromError =
        error.extra<ActiveProfileSummary>('active_profile') ?? activeProfileSummary
      setSwitchState({ target, active: activeFromError, error: isSwitch ? error.message : null })
      return
    }
    if (isSwitch) {
      setSwitchState((current) => (current ? { ...current, error: errorMessage(error) } : current))
    } else {
      setPlayError(error)
      toast.error(errorMessage(error), 'Could not start session')
    }
  }

  const play = (profile: ProfileSummary) => {
    if (pendingId || selectSession.isPending) {
      return
    }
    setPlayError(null)
    setPendingId(profile.id)
    selectSession.mutate(
      { profileId: profile.id, replace: false },
      {
        onSuccess: onSelectSuccess,
        onError: (error) => selectErr(error, profile, false),
      },
    )
  }

  const confirmSwitch = () => {
    if (!switchState || selectSession.isPending) {
      return
    }
    const target = switchState.target
    setPendingId(target.id)
    selectSession.mutate(
      { profileId: target.id, replace: true },
      {
        onSuccess: onSelectSuccess,
        onError: (error) => selectErr(error, target, true),
      },
    )
  }

  const handleCreate = (payload: NewProfilePayload) => {
    if (createProfile.isPending || selectSession.isPending) {
      return
    }
    createProfile.mutate(payload, {
      onSuccess: (data) => {
        setNewOpen(false)
        setPendingId(data.profile.id)
        selectSession.mutate(
          { profileId: data.profile.id, replace: false },
          {
            onSuccess: onSelectSuccess,
            onError: (error) => {
              if (isApiError(error) && error.code === 'session_active') {
                setSwitchState({
                  target: data.profile,
                  active: error.extra<ActiveProfileSummary>('active_profile') ?? activeProfileSummary,
                  error: null,
                })
              } else {
                setPendingId(null)
                toast.error(errorMessage(error), 'Profile created, but session could not start')
              }
            },
          },
        )
      },
    })
  }

  const handleLeave = () => {
    leaveSession.mutate(undefined, {
      onSuccess: () => {
        toast.info('Active session ended. The world is paused at x1.', 'Left session')
        setPlayError(null)
      },
      onError: (error) => {
        toast.error(
          isApiError(error) && error.status === 401
            ? 'That session belongs to another browser. Select its profile to end it.'
            : errorMessage(error),
          'Could not end session',
        )
      },
    })
  }

  const storeOperatorKey = (key: string) => {
    writeString('vault_operator_key', key, 'session')
    setOperatorOpen(false)
    navigate('/operator')
  }

  const serverDown =
    (profiles.isError && !profiles.data) || (bootstrap.isError && !bootstrap.data)
  const selectPending = selectSession.isPending && pendingId != null
  const difficulties = bootstrap.data?.difficulties ?? []
  const startingBalancesCopy =
    difficulties.length > 0
      ? `Create your first profile to enter the world. ${difficulties
          .map(
            (entry) =>
              `${entry.name} starts with ${formatUsd(entry.starting_market_cents)} Market and ${formatUsd(entry.starting_vault_cents)} Vault.`,
          )
          .join(' ')}`
      : 'Create your first profile to enter the world. Each difficulty starts with its own Market and Vault balances.'

  const fallbackItems = useMemo<CampaignItemView[]>(
    () => dealsQuery.data?.sections.flatMap((section) => section.items).slice(0, 3) ?? [],
    [dealsQuery.data?.sections],
  )

  const fallbackSlides = useMemo<FallbackHeroSlide[]>(
    () => [
      {
        id: 'fallback-storefront',
        eyebrow: 'THE VAULT730 SKIN MARKET',
        title: 'Buy, sell and trade CS2 skins.',
        subtitle:
          'One living player-driven economy: a real order book on the Market, daily Vault markdowns and instant buyback quotes. Pick a trader to enter.',
        badge: 'LIVE WORLD',
        ctaLabel: 'Play now',
        ctaLink: '/market',
        items: fallbackItems,
      },
      {
        id: 'fallback-vault',
        eyebrow: 'VAULT730 STOREFRONT',
        title: 'Daily deals. Instant buyback.',
        subtitle:
          'Shop limited-stock promos from the house storefront and sell skins back for Vault Balance whenever intake is open.',
        badge: 'UP TO -65%',
        ctaLabel: 'Shop VAULT730',
        ctaLink: '/vault?promo_only=true&sort=discount',
        accent: '#26ff85',
        gradient: 'linear-gradient(115deg,#1d1330 0%,#4a2bd0 55%,#806cf5 100%)',
        items: fallbackItems,
      },
    ],
    [fallbackItems],
  )

  const dealSections = useMemo<DealSectionView[]>(() => {
    const apiSections = dealsQuery.data?.sections ?? []
    if (apiSections.length > 0) {
      return apiSections.filter((section) => section.items.length > 0)
    }
    return (campaignsQuery.data?.active ?? [])
      .filter((campaign) => campaign.items.length > 0)
      .map((campaign) => ({
        id: `campaign:${campaign.id}`,
        title: campaign.title,
        subtitle: campaign.subtitle,
        badge: campaign.badge,
        kind: campaign.kind,
        theme: campaign.theme,
        accent: campaign.accent,
        gradient: campaign.gradient,
        campaign_id: campaign.id,
        cta: campaign.cta,
        items: campaign.items.slice(0, 8),
        total: campaign.items.length,
      }))
  }, [dealsQuery.data?.sections, campaignsQuery.data?.active])

  const leadingSections = dealSections.slice(0, 3)
  const trailingSections = dealSections.slice(3)
  const campaignList = campaignsQuery.data?.active ?? []

  const stats = bootstrap.data
    ? [
        { label: 'Catalog SKUs', value: bootstrap.data.catalog_counts.skus.toLocaleString('en-US') },
        { label: 'Base items', value: bootstrap.data.catalog_counts.base_items.toLocaleString('en-US') },
        { label: 'Categories', value: bootstrap.data.catalog_counts.categories.toLocaleString('en-US') },
        { label: 'Contacts', value: bootstrap.data.content_counts.contacts.toLocaleString('en-US') },
        { label: 'Quest contracts', value: bootstrap.data.content_counts.quests.toLocaleString('en-US') },
      ]
    : []

  return (
    <div className="min-h-screen bg-bg">
      <LandingHeader
        active={activeProfileSummary}
        onNav={scrollToSection}
        onInstantSell={() => {
          if (activeSession) {
            navigate('/market')
          } else {
            scrollToSection('profiles')
          }
        }}
        onChooseTrader={() => scrollToSection('profiles')}
        onPlayActive={() => navigate('/market')}
      />

      <main className="mx-auto max-w-[1680px] space-y-9 px-4 py-4 pb-16 lg:px-5">
        <CampaignCarousel
          campaigns={campaignList}
          worldTimeMs={campaignsQuery.data?.world_time_ms ?? worldTime}
          loading={campaignsQuery.isLoading}
          fallback={fallbackSlides}
          onShop={goTarget}
          onViewItem={(item) => goTarget(`/vault/${encodeURIComponent(item.sku)}`)}
          ariaLabel="Featured VAULT730 deals"
        />

        <LandingSearch
          onSearch={(query) =>
            goTarget(query ? `/market?search=${encodeURIComponent(query)}` : '/market')
          }
        />

        <div id="deals" className="scroll-mt-20 space-y-8">
          {leadingSections.map((section) => (
            <DealRow
              key={section.id}
              section={section}
              onShopLink={goTarget}
              onViewItem={(item) => goTarget(`/vault/${encodeURIComponent(item.sku)}`)}
            />
          ))}
        </div>

        {serverDown ? (
          <div>
            <ErrorState
              error={profiles.error ?? bootstrap.error}
              title="The VAULT730 server is unavailable"
              onRetry={() => {
                void profiles.refetch()
                void bootstrap.refetch()
              }}
            />
          </div>
        ) : (
          <TraderPickerSection
            profileItems={profileItems}
            activeSession={activeSession}
            isLoading={profiles.isLoading}
            isFetching={profiles.isFetching}
            isError={profiles.isError}
            error={profiles.error}
            pendingId={pendingId}
            selectPending={selectPending}
            playError={playError}
            startingBalancesCopy={startingBalancesCopy}
            leavePending={leaveSession.isPending}
            canCreate={!activeSession && Boolean(bootstrap.data)}
            onRetry={() => void profiles.refetch()}
            onDismissPlayError={() => setPlayError(null)}
            onLeave={handleLeave}
            onOpenNew={() => setNewOpen(true)}
            onOpenOperator={() => setOperatorOpen(true)}
            onPlay={play}
          />
        )}

        {trailingSections.length > 0 && (
          <div className="space-y-8">
            {trailingSections.map((section) => (
              <DealRow
                key={section.id}
                section={section}
                onShopLink={goTarget}
                onViewItem={(item) => goTarget(`/vault/${encodeURIComponent(item.sku)}`)}
              />
            ))}
          </div>
        )}

        <section
          aria-label="World catalog"
          className="grid gap-2 rounded-panel border border-line bg-surface/70 p-3 sm:grid-cols-3 lg:grid-cols-5"
        >
          {bootstrap.isLoading && !bootstrap.data
            ? Array.from({ length: 5 }).map((_, index) => (
                <Skeleton key={index} className="h-14 w-full rounded-card" />
              ))
            : stats.map((stat) => (
                <div key={stat.label} className="rounded-card bg-canvas/45 px-3 py-2.5">
                  <p className="text-[10px] tracking-[0.1em] text-text3 uppercase">{stat.label}</p>
                  <p className="num mt-0.5 text-xl font-bold text-white">{stat.value}</p>
                </div>
              ))}
          {bootstrap.data && (
            <p className="col-span-full flex flex-wrap items-center gap-2 px-1 text-[10.5px] text-text3">
              <span className="num">catalog v{bootstrap.data.catalog_version}</span>
              <span className="num">content v{bootstrap.data.content_version}</span>
              <span className="ml-auto inline-flex items-center gap-1 text-mint">
                One shared live world
              </span>
            </p>
          )}
        </section>
      </main>

      <footer id="faq" className="scroll-mt-20 border-t border-line px-4 py-7 lg:px-5">
        <p className="mx-auto max-w-[1680px] text-[11px] leading-relaxed text-text3">
          VAULT730 is a private, non-commercial fan project with no affiliation with Valve or
          CS.MONEY. Item names and imagery © Valve. Catalog data by ByMykel/CSGO-API (MIT). “Steam
          Price” is a simulated reference price, not the Steam Community Market price. No real money,
          no real trades — every amount shown is simulated.
        </p>
      </footer>

      <NewProfileModal
        open={newOpen}
        bootstrap={bootstrap.data}
        loading={createProfile.isPending || (selectSession.isPending && newOpen)}
        error={createProfile.error}
        onClose={() => {
          if (!createProfile.isPending) {
            setNewOpen(false)
            createProfile.reset()
          }
        }}
        onSubmit={handleCreate}
      />

      <SwitchProfileModal
        open={switchState != null}
        target={switchState?.target ?? null}
        active={switchState?.active ?? null}
        loading={selectSession.isPending}
        errorMessage={switchState?.error ?? null}
        onClose={() => {
          if (!selectSession.isPending) {
            setSwitchState(null)
          }
        }}
        onConfirm={confirmSwitch}
      />

      <OperatorKeyModal
        open={operatorOpen}
        onClose={() => setOperatorOpen(false)}
        onStore={storeOperatorKey}
      />
    </div>
  )
}
