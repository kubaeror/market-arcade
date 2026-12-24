import { type ReactNode, useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import {
  BookOpen,
  Briefcase,
  Clock3,
  Compass,
  CreditCard,
  Gift,
  LogOut,
  Repeat,
  TerminalSquare,
} from 'lucide-react'

import type { MeResponse } from '../../api/types'
import { errorMessage } from '../../api/client'
import { useLeaveSession } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { getOperatorKey } from '../../lib/operatorKey'
import { useToast } from '../ui/ToastContext'

export function ProfileMenu({
  me,
  onOpenRedeem,
  onOpenReport,
}: {
  me: MeResponse
  onOpenRedeem: () => void
  onOpenReport: () => void
}) {
  const [open, setOpen] = useState(false)
  const menuRef = useRef<HTMLDivElement>(null)
  const navigate = useNavigate()
  const leave = useLeaveSession()
  const toast = useToast()
  const operatorKey = open ? getOperatorKey() : ''

  useEffect(() => {
    if (!open) {
      return
    }
    const onDown = (event: MouseEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) {
        setOpen(false)
      }
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setOpen(false)
      }
    }
    document.addEventListener('mousedown', onDown)
    document.addEventListener('keydown', onKey)
    const raf = window.requestAnimationFrame(() => {
      menuRef.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus()
    })
    return () => {
      window.cancelAnimationFrame(raf)
      document.removeEventListener('mousedown', onDown)
      document.removeEventListener('keydown', onKey)
    }
  }, [open])

  const go = (to: string) => {
    setOpen(false)
    navigate(to)
  }

  const handleLeave = () => {
    setOpen(false)
    leave.mutate(undefined, {
      onSuccess: () => {
        toast.info('Session ended. The world is paused at x1.', 'Left session')
        navigate('/profiles')
      },
      onError: (error) => toast.error(errorMessage(error), 'Could not leave session'),
    })
  }

  return (
    <div className="relative" ref={menuRef} data-tour="profile-menu">
      <button
        type="button"
        onClick={() => setOpen((value) => !value)}
        aria-haspopup="menu"
        aria-expanded={open}
        className="flex h-8 items-center gap-1.5 rounded-full border border-line bg-raised/70 py-0.5 pr-2 pl-0.5 transition-colors hover:border-purple/50"
      >
        <span className="sr-only">Profile menu for {me.name}</span>
        <span
          className="flex size-7 items-center justify-center rounded-full text-micro font-bold text-white"
          style={{ backgroundColor: me.avatar.color }}
          aria-hidden
        >
          {me.avatar.initials}
        </span>
        <span
          className="hidden max-w-[96px] truncate text-xs font-medium text-text 2xl:inline"
          aria-hidden
        >
          {me.name}
        </span>
      </button>
      {open && (
        <div
          role="menu"
          aria-label="Profile menu"
          onKeyDown={(event) => {
            if (
              event.key !== 'ArrowDown' &&
              event.key !== 'ArrowUp' &&
              event.key !== 'Home' &&
              event.key !== 'End'
            ) {
              return
            }
            const items = Array.from(
              menuRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [],
            ).filter((node) => !(node as HTMLButtonElement).disabled)
            if (items.length === 0) {
              return
            }
            event.preventDefault()
            const current = items.indexOf(document.activeElement as HTMLElement)
            const next =
              event.key === 'Home'
                ? 0
                : event.key === 'End'
                  ? items.length - 1
                  : (current + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
            items[next]?.focus()
          }}
          className="absolute top-full right-0 z-50 mt-2 w-64 animate-slide-up rounded-card border border-line-strong bg-menu p-1.5 shadow-pop"
        >
          <div className="mb-1 flex items-center gap-3 rounded-lg bg-raised/60 px-2.5 py-2">
            <span
              className="flex size-9 items-center justify-center rounded-full text-xs font-bold text-white"
              style={{ backgroundColor: me.avatar.color }}
              aria-hidden
            >
              {me.avatar.initials}
            </span>
            <div className="min-w-0">
              <p className="truncate text-xs font-semibold text-text">{me.name}</p>
              <p className="num text-micro text-text3">
                Net worth <span className="text-lavender-dim">{formatUsd(me.net_worth_cents)}</span>
              </p>
              <p className="num text-micro text-text3">
                Market Balance{' '}
                <span className="text-lavender-dim">{formatUsd(me.balances.market_cents)}</span>
              </p>
              <p className="num text-micro text-text3">
                Vault Balance{' '}
                <span className="text-lavender-dim">{formatUsd(me.balances.vault_cents)}</span>
              </p>
              {(me.login_streak_days ?? 0) > 0 && (
                <p className="num text-micro text-text3">
                  {me.login_streak_days}-day check-in streak
                  {me.best_login_streak_days != null && me.best_login_streak_days > (me.login_streak_days ?? 0)
                    ? ` · best ${me.best_login_streak_days}`
                    : ''}
                </p>
              )}
            </div>
          </div>
          <MenuButton icon={<CreditCard className="size-3.5" />} onClick={() => go('/credit')}>
            Credit / Lombard
          </MenuButton>
          <MenuButton icon={<Briefcase className="size-3.5" />} onClick={() => go('/office')}>
            Office
          </MenuButton>
          <MenuButton icon={<BookOpen className="size-3.5" />} onClick={() => go('/journal')}>
            Journal
          </MenuButton>
          <MenuButton
            icon={<Clock3 className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              onOpenReport()
            }}
          >
            Offline report
          </MenuButton>
          <MenuButton
            icon={<Compass className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              window.dispatchEvent(new CustomEvent('vault:open-onboarding'))
            }}
          >
            Onboarding guide
          </MenuButton>
          <MenuButton
            icon={<Compass className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              window.dispatchEvent(new CustomEvent('vault:open-tour'))
            }}
          >
            First-steps tour
          </MenuButton>
          <MenuButton
            icon={<Gift className="size-3.5" />}
            onClick={() => {
              setOpen(false)
              onOpenRedeem()
            }}
          >
            Redeem code
          </MenuButton>
          <div className="my-1 h-px bg-line" />
          <MenuButton icon={<Repeat className="size-3.5" />} onClick={() => go('/profiles')}>
            Switch profile
          </MenuButton>
          {operatorKey && (
            <MenuButton
              icon={<TerminalSquare className="size-3.5" />}
              onClick={() => go('/operator')}
            >
              Control Center
            </MenuButton>
          )}
          <div className="my-1 h-px bg-line" />
          <MenuButton icon={<LogOut className="size-3.5" />} tone="loss" onClick={handleLeave}>
            {leave.isPending ? 'Leaving…' : 'Leave session'}
          </MenuButton>
        </div>
      )}
    </div>
  )
}

function MenuButton({
  icon,
  children,
  onClick,
  tone = 'default',
}: {
  icon: ReactNode
  children: ReactNode
  onClick: () => void
  tone?: 'default' | 'loss'
}) {
  return (
    <button
      type="button"
      role="menuitem"
      onClick={onClick}
      className={cn(
        'flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs transition-colors',
        tone === 'loss' ? 'text-loss hover:bg-loss/10' : 'text-text2 hover:bg-white/5 hover:text-text',
      )}
    >
      {icon}
      {children}
    </button>
  )
}
