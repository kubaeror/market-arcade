import { useCallback, useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { Lock, Network, RefreshCw, Search, Sparkles, Users } from 'lucide-react'

import { useContacts } from '../../hooks/queries'
import { usePaths, useQuests } from '../../hooks/progressionQueries'
import { humanizeKey } from '../../lib/format'
import { ContactCard } from '../../components/network/ContactCard'
import { ContactDetailModal } from '../../components/network/ContactDetailModal'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ProgressBar } from '../../components/ui/ProgressBar'
import { SearchInput } from '../../components/ui/SearchInput'
import { Select } from '../../components/ui/Select'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'

export function NetworkPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const contactsQuery = useContacts()
  const pathsQuery = usePaths()
  const selectedId = searchParams.get('contact')
  const questsQuery = useQuests({ group: 'contact' }, Boolean(selectedId))
  const [pathFilter, setPathFilter] = useState('all')
  const [search, setSearch] = useState('')

  const openContact = useCallback(
    (id: string) => {
      const next = new URLSearchParams(searchParams)
      next.set('contact', id)
      setSearchParams(next, { replace: false })
    },
    [searchParams, setSearchParams],
  )
  const closeContact = useCallback(() => {
    const next = new URLSearchParams(searchParams)
    next.delete('contact')
    setSearchParams(next, { replace: true })
  }, [searchParams, setSearchParams])

  const contacts = useMemo(() => contactsQuery.data?.items ?? [], [contactsQuery.data?.items])
  const paths = useMemo(() => pathsQuery.data?.items ?? [], [pathsQuery.data?.items])
  const campaign = pathsQuery.data?.campaign ?? null
  const activePath = pathsQuery.data?.active_path ?? null

  const summary = useMemo(() => {
    let unlocked = 0
    let trustLevels = 0
    let activePerks = 0
    for (const contact of contacts) {
      if (contact.unlocked) {
        unlocked += 1
        trustLevels += contact.level
        activePerks += contact.perks.filter((perk) => perk.unlocked).length
      }
    }
    return { unlocked, total: contacts.length, trustLevels, activePerks }
  }, [contacts])

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    return contacts.filter((contact) => {
      if (pathFilter !== 'all' && !contact.patron_of.includes(pathFilter)) {
        return false
      }
      if (!needle) {
        return true
      }
      return [
        contact.name,
        contact.nickname,
        contact.role,
        contact.firm,
        contact.bio,
        contact.services.join(' '),
      ]
        .join(' ')
        .toLowerCase()
        .includes(needle)
    })
  }, [contacts, pathFilter, search])

  const pathOptions = useMemo(
    () => [
      { value: 'all', label: 'All contacts' },
      ...paths.map((path) => ({
        value: path.id,
        label: `Patrons · ${path.name}`,
      })),
    ],
    [paths],
  )

  const selectedContactName = contacts.find((contact) => contact.id === selectedId)?.name

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(70% 120% at 5% 0%, rgba(183,167,255,0.16), transparent 58%), radial-gradient(65% 110% at 95% 0%, rgba(128,108,245,0.12), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative grid gap-5 p-4 lg:grid-cols-[minmax(0,1fr)_420px] lg:items-center lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-info/35 bg-info/10 text-info shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <Network className="size-5.5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-info/80">Network & trust</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Twelve contacts. Five trust tiers. Real services.
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Earn trust with patrons, allies and independent operators to unlock perks that reshape trading:
                valuation gauges, Quiet Desk access, lot previews, Armory insight, consignment and more. Contacts are
                protected house figures and never disappear through bankruptcy.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                {activePath && (
                  <Badge tone="lavender">
                    Active path: {paths.find((path) => path.id === activePath)?.name ?? humanizeKey(activePath)}
                  </Badge>
                )}
                {campaign && (
                  <Badge tone="lavender-dim">
                    Campaign chapter {campaign.current_chapter}/16 · Act {campaign.current_act}
                  </Badge>
                )}
                {campaign && !campaign.paths_unlocked && (
                  <Badge tone="outline" className="gap-1">
                    <Lock className="size-3" aria-hidden /> Paths unlock at chapter 8
                  </Badge>
                )}
              </div>
            </div>
          </div>

          <div className="space-y-3 rounded-2xl border border-line bg-bg/55 p-4">
            <div className="flex items-center justify-between">
              <p className="micro-label flex items-center gap-1.5 text-text3">
                <Users className="size-3.5" aria-hidden /> Network progress
              </p>
              <span className="num text-xs font-semibold text-text">
                {summary.unlocked} / {summary.total || 12} contacts
              </span>
            </div>
            <ProgressBar value={summary.unlocked} max={Math.max(1, summary.total)} tone="lavender-dim" size="md" showValue />
            <div className="grid grid-cols-3 gap-2 text-center">
              <div className="rounded-xl border border-line bg-surface/60 px-2 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Trust levels</p>
                <p className="num mt-0.5 text-sm font-semibold text-text">{summary.trustLevels} / 60</p>
              </div>
              <div className="rounded-xl border border-line bg-surface/60 px-2 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Active perks</p>
                <p className="num mt-0.5 text-sm font-semibold text-lavender">{summary.activePerks}</p>
              </div>
              <div className="rounded-xl border border-line bg-surface/60 px-2 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Paths unlocked</p>
                <p className="mt-0.5 text-sm font-semibold text-lavender-dim">
                  {campaign?.paths_unlocked ? 'Yes' : 'Ch. 8'}
                </p>
              </div>
            </div>
          </div>
        </div>
      </section>

      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex flex-wrap items-center gap-2">
          <Select
            value={pathFilter}
            onChange={setPathFilter}
            size="sm"
            aria-label="Filter contacts by path patron"
            containerClassName="w-56"
            options={pathOptions}
          />
          <SearchInput
            value={search}
            onChange={setSearch}
            placeholder="Search contacts by name, firm or service…"
            inputSize="sm"
            containerClassName="w-64"
          />
        </div>
        <div className="flex items-center gap-2">
          <span className="text-[11px] text-text3">
            <span className="num text-text2">{filtered.length}</span> of {contacts.length || 12} contacts
          </span>
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<RefreshCw className="size-3.5" />}
            onClick={() => {
              void contactsQuery.refetch()
              void pathsQuery.refetch()
            }}
            loading={contactsQuery.isFetching || pathsQuery.isFetching}
            aria-label="Refresh network"
          />
        </div>
      </div>

      {contactsQuery.isLoading ? (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
          {Array.from({ length: 8 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      ) : contactsQuery.isError ? (
        <ErrorState error={contactsQuery.error} onRetry={() => void contactsQuery.refetch()} />
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={<Search className="size-5" />}
          title="No contacts match these filters"
          description={
            pathFilter !== 'all'
              ? 'Try selecting All contacts or clearing the search to see the full network of 12 contacts.'
              : 'Clear the search to browse all contacts in the network.'
          }
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setSearch('')
                setPathFilter('all')
              }}
            >
              Reset filters
            </Button>
          }
        />
      ) : (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
          {filtered.map((contact) => (
            <ContactCard
              key={contact.id}
              contact={contact}
              paths={paths}
              onOpen={() => openContact(contact.id)}
            />
          ))}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[10px] text-text3">
        <span className="inline-flex items-center gap-1">
          <Sparkles className="size-3 text-lavender" aria-hidden /> Active perks apply immediately across Market,
          VAULT730, Exchange, Lot House and Armory.
        </span>
        <span>Selected contact: {selectedContactName ?? selectedId ?? 'none'}</span>
      </div>

      <ContactDetailModal
        contactId={selectedId}
        open={Boolean(selectedId)}
        onClose={closeContact}
        paths={paths}
        campaign={campaign}
        activePath={activePath}
        contactQuests={questsQuery.data?.items ?? []}
      />
    </div>
  )
}
