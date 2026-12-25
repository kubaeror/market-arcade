import { Link, useLocation } from 'react-router-dom'
import { Lock, LogOut, Repeat, Search, ShieldCheck } from 'lucide-react'

import type { BootstrapResponse, MeResponse, WorldStatusResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { routePrefetchHandlers } from '../../lib/routePrefetch'
import { PRIMARY_NAV, SECONDARY_NAV } from './nav'
import { WorldClockSpeed } from './WorldClockSpeed'
import { Drawer } from '../ui/Drawer'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InstantSellButton } from '../ui/InstantSellButton'

export function MobileNavDrawer({
  open,
  onClose,
  me,
  onLeave,
  leaving,
  bootstrap,
  status,
  worldTime,
  onOpenPalette,
  onOpenInstantSell,
}: {
  open: boolean
  onClose: () => void
  me: MeResponse | undefined
  onLeave: () => void
  leaving: boolean
  bootstrap?: BootstrapResponse
  status?: WorldStatusResponse
  worldTime?: number
  onOpenPalette?: () => void
  onOpenInstantSell?: () => void
}) {
  const location = useLocation()
  const isActive = (to: string) =>
    location.pathname === to || location.pathname.startsWith(`${to}/`)

  return (
    <Drawer
      open={open}
      onClose={onClose}
      side="left"
      width="sm"
      title={
        <span className="flex items-center gap-2">
          <img src="/vault-mark.svg" alt="" className="size-6" />
          VAULT<span className="text-lavender-dim">730</span>
        </span>
      }
      subtitle="Navigate the storefront and trading venue"
      bodyClassName="space-y-5"
    >
      {onOpenInstantSell && (
        <InstantSellButton
          size="md"
          fullWidth
          onClick={() => {
            onClose()
            onOpenInstantSell()
          }}
        />
      )}
      {onOpenPalette && (
        <button
          type="button"
          onClick={() => {
            onClose()
            onOpenPalette()
          }}
          className="flex h-10 w-full items-center gap-2.5 rounded-control border border-line bg-canvas/60 px-3 text-left text-xs text-text3 transition-colors hover:border-purple/50 hover:text-text2"
        >
          <Search className="size-4 text-lavender-dim" aria-hidden />
          <span className="flex-1">Search skins, contacts or jump to…</span>
        </button>
      )}
      <nav aria-label="Mobile primary navigation" className="space-y-1">
        {PRIMARY_NAV.map((item) => {
          const Icon = item.icon
          const active = isActive(item.to)
          return (
            <Link
              key={item.to}
              to={item.to}
              onClick={onClose}
              aria-current={active ? 'page' : undefined}
              {...routePrefetchHandlers(item.to)}
              className={cn(
                'flex items-center gap-3 rounded-control border px-3 py-2.5 text-sm font-medium transition-colors',
                active
                  ? item.tone === 'vault'
                    ? 'border-purple/45 bg-purple/15 text-lavender'
                    : 'border-purple/45 bg-purple/15 text-lavender'
                  : 'border-transparent text-text2 hover:bg-white/5 hover:text-text',
              )}
            >
              <Icon className="size-4" aria-hidden />
              {item.label}
              {active && <span className="ml-auto size-1.5 rounded-full bg-current" aria-hidden />}
            </Link>
          )
        })}
      </nav>

      <div>
        <p className="micro-label mb-2 px-1 text-text3">Tools & records</p>
        <div className="space-y-1">
          {SECONDARY_NAV.map((item) => {
            const Icon = item.icon
            const active = isActive(item.to)
            return (
              <Link
                key={item.to}
                to={item.to}
                onClick={onClose}
                {...routePrefetchHandlers(item.to)}
                className={cn(
                  'flex items-center gap-3 rounded-control px-3 py-2 text-xs font-medium transition-colors',
                  active ? 'bg-white/8 text-text' : 'text-text2 hover:bg-white/5 hover:text-text',
                )}
              >
                <Icon className="size-4" aria-hidden />
                {item.label}
              </Link>
            )
          })}
        </div>
      </div>

      {me && (
        <section
          aria-label="Wallet balances"
          data-testid="mobile-balances"
          className="rounded-card border border-line bg-raised/50 p-3"
        >
          <p className="micro-label mb-2 text-text3">Wallet balances</p>
          <dl className="grid grid-cols-2 gap-2">
            <div
              className="rounded-control border border-lavender-dim/25 bg-canvas/50 px-2.5 py-2"
              aria-label={`Market Balance ${formatUsd(me.balances.market_cents)}`}
            >
              <dt className="flex items-center gap-1.5 text-micro tracking-wide text-text3 uppercase">
                <span
                  className="flex size-4 shrink-0 items-center justify-center rounded-full bg-lavender-dim/20 text-micro font-bold text-lavender-dim"
                  aria-hidden
                >
                  M
                </span>
                Market Balance
              </dt>
              <dd className="num mt-1 text-xs font-semibold text-text">
                {formatUsd(me.balances.market_cents)}
              </dd>
            </div>
            <div
              className="rounded-control border border-purple/30 bg-canvas/50 px-2.5 py-2"
              aria-label={`Vault Balance ${formatUsd(me.balances.vault_cents)}`}
            >
              <dt className="flex items-center gap-1.5 text-micro tracking-wide text-text3 uppercase">
                <span
                  className="flex size-4 shrink-0 items-center justify-center rounded-full bg-purple/25 text-micro font-bold text-lavender"
                  aria-hidden
                >
                  V
                </span>
                Vault Balance
              </dt>
              <dd className="num mt-1 text-xs font-semibold text-text">
                {formatUsd(me.balances.vault_cents)}
              </dd>
            </div>
          </dl>
        </section>
      )}

      {me && (
        <div className="rounded-card border border-line bg-raised/50 p-3">
          <div className="flex items-center gap-2.5">
            <span
              className="flex size-9 items-center justify-center rounded-full text-xs font-bold text-white"
              style={{ backgroundColor: me.avatar.color }}
              aria-hidden
            >
              {me.avatar.initials}
            </span>
            <div className="min-w-0">
              <p className="truncate text-sm font-semibold text-text">{me.name}</p>
              <div className="mt-0.5 flex items-center gap-1.5">
                <Badge tone="lavender">{me.difficulty}</Badge>
                <Badge tone="neutral" className="inline-flex items-center gap-1">
                  <ShieldCheck className="size-3" aria-hidden /> Session live
                </Badge>
              </div>
            </div>
          </div>
          <Link
            to="/profiles"
            onClick={onClose}
            {...routePrefetchHandlers('/profiles')}
            className="mt-3 flex h-9 w-full items-center justify-center gap-2 rounded-control border border-line bg-surface text-xs font-semibold text-text hover:border-purple/50"
          >
            <Repeat className="size-3.5" aria-hidden /> Switch profile
          </Link>
          <Button
            variant="ghost"
            size="sm"
            fullWidth
            className="mt-2 text-loss hover:bg-loss/10 hover:text-loss"
            loading={leaving}
            onClick={onLeave}
            leftIcon={<LogOut className="size-3.5" />}
          >
            Leave session
          </Button>
        </div>
      )}

      {status && (
        <div className="rounded-card border border-line bg-raised/40 p-3">
          <p className="micro-label mb-2 text-text3">World clock &amp; speed</p>
          <WorldClockSpeed
            bootstrap={bootstrap}
            status={status}
            worldTime={worldTime ?? status.world_time_ms}
          />
        </div>
      )}

      <p className="flex items-center gap-1.5 px-1 text-[10px] text-text3">
        <Lock className="size-3" aria-hidden />
        Simulated economy · no real money, no real trades.
      </p>
    </Drawer>
  )
}
