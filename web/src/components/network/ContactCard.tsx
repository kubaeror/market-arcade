import { ArrowUpRight, Lock, Sparkles } from 'lucide-react'
import { Link } from 'react-router-dom'

import type { Contact, PathView } from '../../api/types'
import { cn } from '../../lib/cn'
import { humanizeKey } from '../../lib/format'
import {
  contactPathLink,
  contactServiceActions,
  nextPerkFor,
  pathName,
  trustPips,
} from '../../lib/network'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'
import { Card } from '../ui/Card'

export function ContactCard({
  contact,
  paths,
  onOpen,
}: {
  contact: Contact
  paths: PathView[]
  onOpen: () => void
}) {
  const locked = !contact.unlocked
  const nextPerk = nextPerkFor(contact)
  const pips = trustPips(contact.level)
  const actions = contactServiceActions(contact)
  const primaryAction = actions[0]
  const patronPaths = contact.patron_of
  const allyPaths = contact.ally_of

  return (
    <Card
      className={cn(
        'group relative flex flex-col gap-3 overflow-hidden transition-all duration-200',
        locked ? 'opacity-80 hover:border-line-strong' : 'hover:-translate-y-0.5 hover:border-lavender-dim/30 hover:shadow-pop',
      )}
      data-testid="contact-card"
      data-contact={contact.id}
    >
      <div
        aria-hidden
        className="pointer-events-none absolute inset-x-0 top-0 h-20 opacity-45"
        style={{
          background: `radial-gradient(80% 120% at 12% 0%, ${contact.avatar.color}55, transparent 70%)`,
        }}
      />
      <button
        type="button"
        onClick={onOpen}
        className="absolute inset-0 z-10 rounded-card focus-visible:outline-2 focus-visible:outline-lavender-dim"
        aria-label={`Open ${contact.name} profile`}
      />

      <div className="relative flex items-start gap-3">
        <div className="relative shrink-0">
          <Avatar
            initials={contact.avatar.initials}
            color={contact.avatar.color}
            accent={contact.avatar.accent}
            size="lg"
          />
          {locked && (
            <span className="absolute -right-1 -bottom-1 flex size-5 items-center justify-center rounded-full border border-warn/40 bg-bg text-warn">
              <Lock className="size-2.5" aria-hidden />
            </span>
          )}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-start justify-between gap-2">
            <div className="min-w-0">
              <h3 className="truncate font-display text-sm font-semibold text-text">{contact.name}</h3>
              <p className="truncate text-[11px] text-text2">{contact.role}</p>
              <p className="mt-0.5 truncate text-[10px] text-text3">{contact.firm}</p>
            </div>
            <Badge tone={locked ? 'outline' : 'lavender-dim'} className="shrink-0 gap-1">
              {locked ? 'Locked' : `Trust L${contact.level}`}
            </Badge>
          </div>
          <div className="mt-1.5 flex items-center gap-1" aria-label={locked ? 'Trust locked' : `Trust level ${contact.level} of 5`}>
            {pips.map((pip, index) => (
              <span
                key={index}
                className={cn(
                  'h-1.5 w-4 rounded-full',
                  pip === 'filled' ? 'bg-lavender-dim' : 'bg-white/10',
                )}
                aria-hidden
              />
            ))}
            <span className="ml-1 text-[10px] text-text3">{locked ? 'Unlock to earn trust' : `${contact.level}/5`}</span>
          </div>
        </div>
      </div>

      <div className="relative flex flex-wrap gap-1.5">
        {patronPaths.map((pathId) => (
          <Badge key={`patron-${pathId}`} tone="lavender">
            Patron · {pathName(paths, pathId)}
          </Badge>
        ))}
        {allyPaths.map((pathId) => (
          <Badge key={`ally-${pathId}`} tone="lavender-dim">
            Ally · {pathName(paths, pathId)}
          </Badge>
        ))}
        {patronPaths.length === 0 && allyPaths.length === 0 && (
          <Badge tone="outline">Independent</Badge>
        )}
        {paths.some((path) => contactPathLink(path, contact.id) === 'patron') &&
          patronPaths.length === 0 && <Badge tone="lavender">Patron</Badge>}
      </div>

      <div
        className={cn(
          'relative rounded-xl border px-3 py-2 text-[11px] leading-relaxed',
          locked ? 'border-warn/25 bg-warn/6 text-text2' : 'border-line bg-bg/50 text-text2',
        )}
      >
        <p className="flex items-start gap-1.5">
          {locked ? (
            <Lock className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
          ) : (
            <Sparkles className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
          )}
          <span>
            {locked
              ? `Not in your network yet. Progress The Vault Files campaign or meet contact milestones to unlock ${contact.name.split(' ')[0]} — ${nextPerk.label}.`
              : nextPerk.label}
          </span>
        </p>
        {!locked && contact.active_features.length > 0 && (
          <p className="mt-1 text-[10px] text-text3">
            Active features: {contact.active_features.slice(0, 3).map((tag) => humanizeKey(tag)).join(' · ')}
            {contact.active_features.length > 3 ? ` +${contact.active_features.length - 3}` : ''}
          </p>
        )}
      </div>

      <footer className="relative mt-auto flex items-center justify-between gap-2 border-t border-line pt-3">
        <span className="truncate text-[10px] text-text3">{contact.nickname || contact.firm}</span>
        {locked ? (
          <span className="inline-flex items-center gap-1 text-[10px] text-warn">
            <Lock className="size-3" aria-hidden /> Unlock to access services
          </span>
        ) : (
          primaryAction && (
            <Link
              to={primaryAction.to}
              className={cn(buttonClasses('secondary', 'xs'), 'relative z-20')}
              onClick={(event) => event.stopPropagation()}
            >
              {primaryAction.label}
              <ArrowUpRight className="size-3" aria-hidden />
            </Link>
          )
        )}
      </footer>
    </Card>
  )
}
