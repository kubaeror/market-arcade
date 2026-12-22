import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, Clock3, Compass, Newspaper, ScrollText, ShieldCheck, Sparkles, Wallet } from 'lucide-react'

import { Modal } from '../ui/Modal'
import { Button } from '../ui/Button'

export function OnboardingModal({
  open,
  profileName,
  onClose,
}: {
  open: boolean
  profileName: string
  onClose: () => void
}) {
  return (
    <Modal
      open={open}
      onClose={onClose}
      size="lg"
      title={null}
      ariaLabel="Welcome to VAULT730 onboarding"
      hideClose
      footer={
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap gap-3 text-xs">
            <Link to="/quests" onClick={onClose} className="inline-flex items-center gap-1 text-lavender-dim hover:underline">
              <ScrollText className="size-3.5" aria-hidden /> First quests
            </Link>
            <Link to="/network" onClick={onClose} className="inline-flex items-center gap-1 text-text2 hover:text-text">
              <Compass className="size-3.5" aria-hidden /> Meet the contacts
            </Link>
            <Link to="/vault" onClick={onClose} className="inline-flex items-center gap-1 text-lavender-dim hover:underline">
              <Sparkles className="size-3.5" aria-hidden /> Tour VAULT730
            </Link>
            <Link to="/news" onClick={onClose} className="inline-flex items-center gap-1 text-text2 hover:text-text">
              <Newspaper className="size-3.5" aria-hidden /> Read the Newsroom
            </Link>
          </div>
          <div className="flex items-center gap-2">
            <Button
              variant="secondary"
              onClick={() => {
                onClose()
                window.dispatchEvent(new CustomEvent('vault:open-tour'))
              }}
            >
              Take the tour
            </Button>
            <Button variant="primary" onClick={onClose} rightIcon={<ArrowRight className="size-4" />}>
              Start trading
            </Button>
          </div>
        </div>
      }
    >
      <div className="space-y-5">
        <div className="relative overflow-hidden rounded-panel border border-purple/30 bg-gradient-to-br from-purple/15 via-surface to-lavender-dim/5 p-5">
          <div className="bg-grid pointer-events-none absolute inset-0 opacity-50" aria-hidden />
          <div className="relative flex flex-col gap-3 sm:flex-row sm:items-center">
            <img src="/vault-mark.svg" alt="" className="size-14 shrink-0" />
            <div>
              <p className="micro-label text-lavender-dim">Welcome to VAULT730</p>
              <h2 className="mt-1 font-display text-2xl font-bold tracking-tight">
                {profileName}, the world is already <span className="text-gradient-brand">live</span>.
              </h2>
              <p className="mt-1.5 max-w-xl text-sm leading-relaxed text-text2">
                Trade real CS2 skins against a real order book, shop the VAULT730 storefront and
                build your net worth — entirely in a simulated economy. No real money, no real
                trades.
              </p>
            </div>
          </div>
        </div>

        <div className="grid gap-3 md:grid-cols-3">
          <InfoCard
            icon={<Wallet className="size-4" />}
            tone="lavender-dim"
            title="Two separate balances"
            text={
              <>
                <span className="text-lavender-dim">Market Balance</span> settles the order book and seller
                fees. <span className="text-lavender-dim">Vault Balance</span> settles VAULT730, lots and
                house services. Funds move between platforms <strong>only through trades</strong>.
              </>
            }
          />
          <InfoCard
            icon={<Clock3 className="size-4" />}
            tone="lavender"
            title="One living world clock"
            text={
              <>
                The world ticks every 5 game minutes. Speed presets{' '}
                <span className="num text-lavender-dim">x1 – x1000</span> affect the whole world; offline
                catch-up always runs at x1 and ends with an Offline Report.
              </>
            }
          />
          <InfoCard
            icon={<ShieldCheck className="size-4" />}
            tone="lavender-dim"
            title="Server-authoritative"
            text={
              <>
                Every price, FVM, spread, fee, odds and outcome is computed by the Rust engine. Your
                browser only formats and renders what the API returns.
              </>
            }
          />
        </div>

        <div className="rounded-card border border-line bg-bg/50 px-4 py-3 text-xs leading-relaxed text-text3">
          <strong className="text-text2">First steps:</strong> check the Market for discounted
          asks, place a limit bid, open the Daily Contracts and job board under Quests, trade world
          outcomes on Vault Predictions and say hello to Mara Voss at the Liquidity Desk. The
          category rail and ticker stay above every storefront page; your live Market and Vault
          balances sit in the top bar. Reopen this guide from Profile menu → Onboarding guide at any time, or switch profiles when you want to try another difficulty.
        </div>
      </div>
    </Modal>
  )
}

function InfoCard({
  icon,
  title,
  text,
  tone,
}: {
  icon: ReactNode
  title: string
  text: ReactNode
  tone: 'lavender-dim' | 'lavender'
}) {
  return (
    <div className="rounded-card border border-line bg-raised/40 p-3.5">
      <div
        className={`mb-2 flex size-8 items-center justify-center rounded-[9px] border ${
          tone === 'lavender-dim'
            ? 'border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim'
            : 'border-purple/35 bg-purple/15 text-lavender-dim'
        }`}
      >
        {icon}
      </div>
      <h3 className="font-display text-sm font-semibold text-text">{title}</h3>
      <p className="mt-1.5 text-xs leading-relaxed text-text2">{text}</p>
    </div>
  )
}
