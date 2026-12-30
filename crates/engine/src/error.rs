//! Structured engine errors mapped to API error codes by the server.

use domain::DomainError;
use domain::enums::LockScope;
use serde::{Deserialize, Serialize};

/// Machine-readable error payload embedded in basket leg results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineErrorInfo {
    /// Stable `snake_case` code (same as the API error envelope).
    pub code: String,
    /// Human-readable English message.
    pub message: String,
}

/// Errors returned by pure world operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorldError {
    /// Profile name failed validation (1–24 trimmed characters, no control
    /// characters).
    #[error("invalid profile name: {0}")]
    InvalidName(String),
    /// An active (non-retired) profile already uses this name.
    #[error("profile name `{0}` is already taken")]
    NameTaken(String),
    /// Avatar initials or color are malformed.
    #[error("invalid avatar: {0}")]
    InvalidAvatar(String),
    /// Unknown difficulty key.
    #[error("invalid difficulty `{0}`")]
    InvalidDifficulty(String),
    /// The active profile limit has been reached.
    #[error("profile limit reached (maximum {0})")]
    ProfileLimit(usize),
    /// No profile with this id exists.
    #[error("profile not found")]
    ProfileNotFound,
    /// The profile has been retired and cannot act.
    #[error("profile is retired")]
    ProfileRetired,
    /// The profile was already retired.
    #[error("profile is already retired")]
    ProfileAlreadyRetired,
    /// The profile cannot be permanently deleted while open references remain.
    #[error("profile deletion blocked by remaining references: {blockers:?}")]
    ProfileDeleteBlocked {
        /// Stable blocker tags such as `active_session` or `market_orders`.
        blockers: Vec<&'static str>,
    },
    /// Another profile holds the single active session.
    #[error("world is already being played by {profile_name}")]
    SessionActive {
        /// Active profile id.
        profile_id: String,
        /// Active profile display name.
        profile_name: String,
    },
    /// No session is active.
    #[error("no active session")]
    NoActiveSession,
    /// The presented session id does not match the active session.
    #[error("session does not match the active session")]
    SessionMismatch,
    /// Offline catch-up is still running for the active session.
    #[error("offline catch-up is still in progress")]
    CatchingUp,
    /// `PriceBook` application was requested during a tick or catch-up.
    #[error("pricebook cannot be applied now: {0}")]
    PriceBookBusy(String),
    /// The requested speed is not an allowed preset.
    #[error("speed x{speed} is not allowed")]
    InvalidSpeed {
        /// Rejected speed multiplier.
        speed: u64,
    },
    /// The code is unknown or malformed.
    #[error("invalid code")]
    InvalidCode,
    /// The code has expired in real UTC time.
    #[error("code has expired")]
    CodeExpired,
    /// This profile already redeemed a per-profile-once code.
    #[error("code was already redeemed by this profile")]
    CodeAlreadyRedeemed,
    /// The global redemption limit was reached.
    #[error("code redemption limit reached")]
    CodeLimitReached,
    /// The code was revoked by the operator.
    #[error("code was revoked")]
    CodeRevoked,
    /// The code is not in the world.
    #[error("code not found")]
    CodeNotFound,
    /// A code with the same normalized string already exists.
    #[error("code already exists")]
    CodeExists,
    /// Code definition failed validation.
    #[error("invalid code definition: {0}")]
    InvalidCodeDefinition(String),
    /// Amount is zero, negative or above the allowed cap.
    #[error("invalid amount: {0}")]
    InvalidAmount(String),
    /// A snapshot could not be decoded or migrated.
    #[error("snapshot error: {0}")]
    Snapshot(String),
    /// Unknown SKU or market actor referenced by an order/query.
    #[error("unknown SKU `{0}`")]
    InvalidSku(String),
    /// Malformed or invalid games request.
    #[error("invalid game request: {0}")]
    InvalidGameRequest(String),
    /// Games artifact or usable pricing is unavailable.
    #[error("games unavailable")]
    GamesUnavailable,
    /// Invalid game preferences patch or stored preference shape.
    #[error("invalid game preferences: {0}")]
    InvalidGamePreferences(String),
    /// Invalid profile preferences patch or stored preference shape.
    #[error("invalid profile preferences: {0}")]
    InvalidProfilePreferences(String),
    /// Malformed Upgrader plan shape.
    #[error("invalid upgrade plan: {0}")]
    InvalidUpgradePlan(String),
    /// Upgrader target is excluded, missing, vanilla or lacks a usable price.
    #[error("upgrade target is invalid: {0}")]
    UpgradeTargetInvalid(String),
    /// Upgrader target expected intrinsic value does not exceed the stake.
    #[error("upgrade target is not more valuable than the stake")]
    UpgradeTargetTooCheap,
    /// Upgrader raw chance is below the 1% floor.
    #[error("upgrade chance is below the 1% floor")]
    UpgradeChanceTooLow,
    /// Upgrader stake exceeds 20 item units.
    #[error("upgrade stake exceeds 20 item units")]
    UpgradeTooManyItems,
    /// Upgrader item is unavailable (locked, escrowed, collateral, promo or insufficient stack units).
    #[error("upgrade item is unavailable: {0}")]
    UpgradeItemUnavailable(String),
    /// Atomic game result action batch failed for one item.
    #[error("{message}")]
    GameResultActionFailed {
        /// Failing item reference id.
        item_id: String,
        /// Error code of the failing item action.
        code: String,
        /// Human-readable failure reason.
        message: String,
    },
    /// Unknown game case id.
    #[error("game case `{0}` not found")]
    GameCaseNotFound(String),
    /// Seasonal game case is unavailable outside its season.
    #[error("game case `{0}` is unavailable this season")]
    GameCaseUnavailableSeason(String),
    /// Event-tagged game case requires an active matching long-lived event/boom.
    #[error("game case `{0}` is unavailable without an active event")]
    GameCaseUnavailableEvent(String),
    /// Fewer eligible bots than requested for a case battle.
    #[error("insufficient battle bots: requested {requested}, available {available}")]
    InsufficientBattleBots {
        /// Requested opponent count.
        requested: u32,
        /// Eligible bot count.
        available: u32,
    },
    /// Progression claim targets a season other than the current one.
    #[error("stale season claim: the current season has changed")]
    StaleSeasonClaim,
    /// The SKU is known but is not tradable anywhere (keys, collectibles and
    /// souvenir-only stickers).
    #[error("item is not tradable")]
    ItemNotTradable {
        /// Rejected SKU id.
        sku: String,
    },
    /// Order/limit price is zero, negative, overflowed or missing.
    #[error("invalid price: {0}")]
    InvalidPrice(String),
    /// Quantity is zero, negative, above the cap or inconsistent.
    #[error("invalid quantity: {0}")]
    InvalidQty(String),
    /// Order kind is not `limit`, `market` or `iceberg` (or a disabled
    /// optional advanced order kind).
    #[error("invalid order kind `{0}`")]
    InvalidOrderKind(String),
    /// Side is not `buy` or `sell`.
    #[error("invalid order side `{0}`")]
    InvalidSide(String),
    /// Iceberg parameters are inconsistent (`tip_qty` bounds, minimum size).
    #[error("invalid iceberg: {0}")]
    InvalidIceberg(String),
    /// Ladder parameters are invalid (steps, prices, distribution, quantities).
    #[error("invalid ladder: {0}")]
    InvalidLadder(String),
    /// Basket request shape is invalid (empty, too many legs, unknown leg).
    #[error("invalid basket: {0}")]
    InvalidBasket(String),
    /// Ladder distribution mode is unknown.
    #[error("invalid ladder distribution `{0}`")]
    InvalidDistribution(String),
    /// Buyer lacks available Market Balance for the required cash.
    #[error(
        "insufficient funds: {} required, {} available",
        domain::format_usd_cents(*required_cents),
        domain::format_usd_cents(*available_cents)
    )]
    InsufficientFunds {
        /// Cash required in cents (immediate fills + resting escrow).
        required_cents: i64,
        /// Available Market Balance in cents.
        available_cents: i64,
    },
    /// Seller lacks enough unlocked, unescrowed units of the SKU.
    #[error("insufficient items: {requested} requested, {available} available")]
    InsufficientItems {
        /// Requested SKU.
        sku: String,
        /// Requested units.
        requested: u64,
        /// Available unlocked units.
        available: u64,
    },
    /// A selected unit is locked by a trade lock.
    #[error("item is locked until {unlock_at_ms}")]
    ItemLocked {
        /// Locked instance or stack id.
        item_id: String,
        /// Game-time unlock timestamp in milliseconds.
        unlock_at_ms: i64,
        /// Lock platform scope (`market`, `non_market`, `both`).
        lock_scope: LockScope,
    },
    /// The incoming order would only match the same profile's resting orders.
    #[error("self-match is forbidden; the crossed orders belong to the same owner")]
    SelfMatch,
    /// No resting liquidity matches the market order's confirm price.
    #[error("no resting liquidity matches the order")]
    NoLiquidity,
    /// Order id does not exist or is not owned by the acting profile.
    #[error("order not found")]
    OrderNotFound,
    /// A selected liquidity quote id is expired, unknown or revision-stale.
    #[error("market quote `{quote_id}` is stale: {reason}")]
    MarketQuoteStale {
        /// Requested quote id.
        quote_id: String,
        /// Deterministic stale reason tag.
        reason: String,
    },
    /// Order or ladder is already terminal.
    #[error("order is not open")]
    OrderNotOpen,
    /// Ladder id does not exist or is not owned by the acting profile.
    #[error("ladder not found")]
    LadderNotFound,
    /// Owner already has the maximum allowed number of pending orders.
    #[error("pending order limit reached (maximum {max})")]
    OrderLimit {
        /// Maximum pending orders.
        max: u64,
    },
    /// A selected Vault offer/level id is expired, unknown, generation-stale
    /// or outside the requested price/slippage cap.
    #[error("vault offer `{offer_id}` is stale: {reason}")]
    VaultOfferStale {
        /// Requested u32 offer/level id (0 for request-level guard).
        offer_id: u32,
        /// Deterministic stale reason tag.
        reason: String,
    },
    /// VAULT730 intake is FULL or otherwise not buying this SKU.
    #[error("VAULT730 is not buying this item right now")]
    VaultIntakeFull {
        /// SKU rejected by intake.
        sku: String,
    },
    /// Per-profile rolling intake quota would be exceeded.
    #[error("intake quota exceeded ({scope}); {remaining} units remaining")]
    VaultQuotaExceeded {
        /// `units`, `sku_units` or `value`.
        scope: String,
        /// Remaining allowance before this request.
        remaining: u64,
    },
    /// House liquidity reserve is too low to pay for another buyback.
    #[error("VAULT730 buyback reserve is below its operating floor")]
    VaultReserveLow,
    /// Buyback is suspended because a sale-price rounding guard cannot hold.
    #[error("VAULT730 buyback for this item is temporarily suspended")]
    VaultBuybackSuspended {
        /// SKU suspended.
        sku: String,
    },
    /// Storefront stock cannot cover the requested quantity.
    #[error("VAULT730 stock is insufficient: {requested} requested, {available} available")]
    VaultOutOfStock {
        /// SKU requested.
        sku: String,
        /// Requested units.
        requested: u64,
        /// Available stock units.
        available: u64,
    },
    /// Checkout totals or prices changed since the preview.
    #[error("checkout needs revalidation: prices or stock changed")]
    VaultCheckoutConflict {
        /// Changed lines returned to the client.
        changed_lines: Vec<crate::vault::state::CheckoutChange>,
        /// New total in cents at current prices.
        new_total_cents: i64,
    },
    /// Give-side value exceeds receive-side value in a Vault Shop trade.
    #[error(
        "give-side value {} exceeds receive-side value {}",
        domain::format_usd_cents(*give_value_cents),
        domain::format_usd_cents(*receive_value_cents)
    )]
    InsufficientShopValue {
        /// Give-side `TradeDesk` receive valuation in cents.
        give_value_cents: i64,
        /// Receive-side Vault retail sale value in cents.
        receive_value_cents: i64,
    },
    /// Shop trade stock, prices, promos, instances or expected totals changed.
    #[error("shop trade needs revalidation: items, prices, promos or totals changed")]
    ShopTradeConflict {
        /// Changed lines and synthetic total/top-up/give-value entries.
        changed_lines: Vec<crate::vault::state::CheckoutChange>,
        /// Current receive-side total in cents.
        new_total_cents: i64,
        /// Current give-side value in cents.
        give_value_cents: i64,
        /// Current required Vault Balance top-up in cents.
        required_topup_cents: i64,
    },
    /// A key-required container lacks enough matching keys.
    #[error("not enough keys for container: need {required}, have {available}")]
    MissingKeys {
        /// Container SKU being opened.
        container_sku: String,
        /// Required key SKU.
        key_sku: String,
        /// Keys required.
        required: u64,
        /// Keys available.
        available: u64,
    },
    /// Unknown or non-openable container.
    #[error("container is not openable: {0}")]
    ContainerNotOpenable(String),
    /// Quest id is unknown.
    #[error("quest not found")]
    QuestNotFound(String),
    /// Quest exists but is not in a state that allows this action.
    #[error("quest is not available: {0}")]
    QuestNotAvailable(String),
    /// Quest prerequisites (completed quests, flags, trust) are not met.
    #[error("quest prerequisites are not met: {0}")]
    PrerequisitesNotMet(String),
    /// A branching choice must be made before claiming.
    #[error("quest requires a choice before it can be completed")]
    ChoiceRequired,
    /// Choice id is not part of the quest definition.
    #[error("invalid choice `{0}`")]
    InvalidChoice(String),
    /// Quest objectives are not complete yet.
    #[error("quest objectives are not complete")]
    QuestNotCompleted,
    /// Daily contract active slot limit reached.
    #[error("daily contract limit reached (maximum {max})")]
    DailyContractLimit {
        /// Maximum active daily contracts.
        max: u8,
    },
    /// Path job active slot limit reached.
    #[error("job limit reached (maximum {max})")]
    JobLimit {
        /// Maximum active jobs.
        max: u8,
    },
    /// Quest tracker pin limit reached.
    #[error("quest tracker is full (maximum {max})")]
    TrackerFull {
        /// Maximum tracked quests.
        max: usize,
    },
    /// Path declaration is not unlocked yet (chapter 8).
    #[error("paths unlock after campaign chapter {chapter} is reached")]
    PathLocked {
        /// Required chapter.
        chapter: u8,
    },
    /// Unknown skill path id.
    #[error("unknown path `{0}`")]
    InvalidPath(String),
    /// Armory offer id does not belong to the current rotation.
    #[error("armory offer `{0}` is not in the current rotation")]
    ArmoryOfferNotFound(String),
    /// Armory offer has expired (rotation rolled over).
    #[error("armory offer `{0}` has expired")]
    ArmoryOfferExpired(String),
    /// Not enough Armory credits for a redemption.
    #[error("insufficient armory credits: {required} required, {available} available")]
    ArmoryInsufficientCredits {
        /// Credits required.
        required: i64,
        /// Credits available.
        available: i64,
    },
    /// Per-profile redemption limit for an offer was reached.
    #[error("armory redemption limit reached for `{offer}` (maximum {max})")]
    ArmoryRedeemLimit {
        /// Offer id.
        offer: String,
        /// Limit.
        max: u64,
    },
    /// Current live/reference FVM would exceed the configured Armory EV or
    /// per-profile redemption value cap for this offer.
    #[error(
        "armory offer `{offer}` current value {fvm_cents} exceeds redemption cap {max_fvm_cents}"
    )]
    ArmoryOfferValueLimit {
        /// Offer id.
        offer: String,
        /// Current total FVM value of one redemption in cents.
        fvm_cents: i64,
        /// Maximum allowed total FVM value in cents.
        max_fvm_cents: i64,
    },
    /// Maximum concurrent active Armory Passes reached.
    #[error("armory pass limit reached (maximum {max} active passes)")]
    ArmoryPassLimit {
        /// Maximum active passes.
        max: u8,
    },
    /// Invalid trade-up contract inputs or constraints.
    #[error("invalid trade-up contract: {0}")]
    InvalidTradeUp(String),
    /// Invalid sticker craft request.
    #[error("invalid sticker craft: {0}")]
    InvalidStickerCraft(String),
    /// Invalid sticker scrape request.
    #[error("invalid sticker scrape: {0}")]
    InvalidStickerScrape(String),
    /// Item is not eligible for provenance/certification.
    #[error("item is not provenance eligible")]
    ProvenanceIneligible {
        /// SKU of the rejected item.
        sku: String,
    },
    /// Required contact is locked.
    #[error("contact is locked")]
    ContactLocked {
        /// Contact id.
        contact: String,
    },
    /// Contact trust level is below the required threshold.
    #[error("contact trust level {current} is below required level {required}")]
    TrustTooLow {
        /// Contact id.
        contact: String,
        /// Required trust level.
        required: u8,
        /// Current trust level.
        current: u8,
    },
    /// This instance already carries a curator certificate.
    #[error("item is already certified")]
    AlreadyCertified {
        /// Certified instance id.
        instance_id: String,
    },
    /// Per-profile daily certification cap reached.
    #[error("certification limit reached (maximum {max} per game day)")]
    CertificationLimit {
        /// Maximum certifications per day.
        max: u8,
    },
    /// Locker id not found on this profile.
    #[error("locker not found")]
    LockerNotFound,
    /// Locker cap reached.
    #[error("locker limit reached (maximum {max})")]
    LockerLimit {
        /// Maximum lockers.
        max: u32,
    },
    /// Locker fields failed validation.
    #[error("invalid locker: {0}")]
    InvalidLocker(String),
    /// Auto-file rule fields failed validation.
    #[error("invalid auto-file rule: {0}")]
    InvalidAutoFileRule(String),
    /// Auto-buy rule fields failed validation.
    #[error("invalid auto-buy rule: {0}")]
    InvalidAutoBuyRule(String),
    /// Auto-buy rule id not found for the profile.
    #[error("auto-buy rule not found")]
    AutoBuyRuleNotFound,
    /// Auto-file rule id not found.
    #[error("auto-file rule not found")]
    RuleNotFound,
    /// Unique instance id unknown or not owned by the actor.
    #[error("item instance not found")]
    InstanceNotFound {
        /// Instance id.
        instance_id: String,
    },
    /// Exchange partner id is unknown or unavailable.
    #[error("partner `{0}` not found")]
    PartnerNotFound(String),
    /// Exchange offer id unknown or not visible to this profile.
    #[error("offer not found")]
    OfferNotFound,
    /// Exchange or Quiet offer is no longer open.
    #[error("offer is not pending")]
    OfferNotPending,
    /// Exchange offer shape or transition is invalid.
    #[error("invalid offer: {0}")]
    InvalidOffer(String),
    /// Wanted ad id unknown or not visible.
    #[error("wanted ad not found")]
    WantedAdNotFound,
    /// Wanted ad is closed, filled or expired.
    #[error("wanted ad is not open")]
    WantedAdClosed,
    /// Seller has no matching inventory for a Wanted ad.
    #[error("no matching inventory for the wanted ad")]
    WantedNoMatch,
    /// Delivered item does not satisfy the Wanted ad criteria.
    #[error("wanted criteria mismatch: {0}")]
    WantedCriteriaMismatch(String),
    /// Wanted ad request is malformed.
    #[error("invalid wanted ad: {0}")]
    InvalidWantedAd(String),
    /// OTC desk key is unknown.
    #[error("otc desk `{0}` not found")]
    OtcDeskNotFound(String),
    /// Negotiated OTC price is outside the allowed desk band.
    #[error("negotiated OTC price is outside the allowed band")]
    OtcPriceOutOfRange,
    /// OTC ticket violates desk minimum or maximum size.
    #[error("OTC ticket violates desk size limits")]
    OtcMinTicket,
    /// OTC desk/quantity/availability limit was exceeded.
    #[error("OTC limit: {0}")]
    OtcLimit(String),
    /// Quiet deal id unknown or not owned by this profile.
    #[error("quiet deal not found")]
    QuietDealNotFound,
    /// Quiet deal is not open.
    #[error("quiet deal is not pending")]
    QuietDealNotPending,
    /// Quiet Desk cooling-off blocks new deals.
    #[error("quiet desk cooling-off active at exposure {exposure}; resume below {resume_below}")]
    QuietCoolingOff {
        /// Current exposure.
        exposure: i64,
        /// Threshold to clear cooling-off.
        resume_below: i64,
    },
    /// Quiet Desk depth/ticket/counterparty limit exceeded.
    #[error("quiet desk limit: {0}")]
    QuietLimit(String),
    /// Quiet deal request is malformed.
    #[error("invalid quiet deal: {0}")]
    InvalidQuietDeal(String),
    /// Lot id unknown.
    #[error("lot not found")]
    LotNotFound,
    /// Lot is not live or cannot accept the action.
    #[error("lot is not open")]
    LotNotOpen,
    /// Bid is below the current minimum next bid.
    #[error("bid too low: minimum is {}", domain::format_usd_cents(*minimum_cents))]
    LotBidTooLow {
        /// Minimum acceptable bid in cents.
        minimum_cents: i64,
    },
    /// Seller/owner cannot bid on or buy their own lot.
    #[error("cannot bid on or buy your own lot")]
    LotSelfBid,
    /// Auction/liquidation with bids cannot be cancelled by the seller.
    #[error("lot has bids and cannot be cancelled")]
    LotHasBids,
    /// Active lot cap reached.
    #[error("active lot limit reached (maximum {max})")]
    LotLimit {
        /// Maximum active lots.
        max: u8,
    },
    /// Lot request is malformed.
    #[error("invalid lot: {0}")]
    InvalidLot(String),

    /// Unknown world event template or kind.
    #[error("world event `{0}` not found")]
    EventNotFound(String),
    /// Unknown autonomous agent firm id.
    #[error("agent `{0}` not found")]
    AgentNotFound(String),
    /// Unknown rival firm id.
    #[error("rival `{0}` not found")]
    RivalNotFound(String),
    /// Unknown rival challenge or template id.
    #[error("rival challenge `{0}` not found")]
    ChallengeNotFound(String),
    /// Challenge is not in the required state.
    #[error("rival challenge is not available ({0})")]
    ChallengeNotAvailable(String),
    /// Challenge limit/cooldown reached.
    #[error("rival challenge limit reached (maximum {max})")]
    ChallengeLimit {
        /// Maximum allowed count.
        max: u32,
    },
    /// Profile is already in the trader league.
    #[error("profile is already in the league")]
    AlreadyInLeague,
    /// Profile is not in the trader league.
    #[error("profile is not in the league")]
    NotInLeague,
    /// Prediction market was not found.
    #[error("prediction market `{0}` not found")]
    PredictionMarketNotFound(String),
    /// Prediction market trading is closed (past `close_at` or resolved).
    #[error("prediction market is closed for trading")]
    MarketClosed,
    /// Config-gated derivative instruments are disabled.
    #[error("derivative instruments are disabled")]
    InstrumentDisabled,
    /// Instrument id does not exist.
    #[error("instrument not found: {0}")]
    InstrumentNotFound(String),
    /// Instrument request/definition violates validation rules.
    #[error("invalid instrument: {0}")]
    InstrumentRuleViolation(String),
    /// Instrument exposure, pool, payout or position cap exceeded.
    #[error("instrument cap exceeded: {0}")]
    InstrumentCapExceeded(String),
    /// Actor does not hold enough outcome shares to sell.
    #[error("insufficient outcome shares: requested {requested}, available {available}")]
    InsufficientShares {
        /// Requested shares in micro-units.
        requested: u64,
        /// Available shares in micro-units.
        available: u64,
    },
    /// Prediction exposure cap (per-profile or per-market payout) exceeded.
    #[error("prediction cap exceeded: {0}")]
    PredictionCapExceeded(String),
    /// Invalid prediction trade request.
    #[error("invalid prediction request: {0}")]
    InvalidPrediction(String),
    /// Credit account has no active loan.
    #[error("no active credit loan")]
    CreditNoLoan,
    /// Actor already has an active credit loan.
    #[error("an active credit loan already exists")]
    CreditLoanExists,
    /// Requested loan exceeds the allowed LTV or house credit budget.
    #[error("ltv exceeded: ltv {ltv_bps} bps, maximum {max_ltv_bps} bps")]
    LtvExceeded {
        /// Resulting or requested LTV in bps.
        ltv_bps: i64,
        /// Maximum allowed LTV in bps.
        max_ltv_bps: i64,
    },
    /// Global House credit budget does not cover the requested loan.
    #[error(
        "house credit budget exceeded: requested {}, available {}",
        domain::format_usd_cents(*requested_cents),
        domain::format_usd_cents(*available_cents)
    )]
    HouseCreditBudgetExceeded {
        /// Requested principal in cents.
        requested_cents: i64,
        /// Remaining house credit budget in cents.
        available_cents: i64,
    },
    /// Item is pledged as credit collateral and cannot be used elsewhere.
    #[error("item is locked as credit collateral")]
    CollateralLocked {
        /// Collateral instance/stack id or SKU.
        item_id: String,
    },
    /// Collateral selection is empty or invalid.
    #[error("invalid collateral: {0}")]
    InvalidCollateral(String),
    /// A margin call grace period is currently active.
    #[error("margin call grace period active until {deadline_ms}")]
    MarginGraceActive {
        /// Grace deadline in game milliseconds.
        deadline_ms: i64,
    },
    /// Invalid credit request amount.
    #[error("invalid credit amount: {0}")]
    InvalidCreditAmount(String),
    /// Interbank credit is disabled in world configuration.
    #[error("interbank credit is disabled")]
    InterbankDisabled,
    /// Interbank offer does not exist or is no longer active.
    #[error("interbank offer not found")]
    InterbankOfferNotFound,
    /// Interbank loan does not exist.
    #[error("interbank loan not found")]
    InterbankLoanNotFound,
    /// Interbank request violates configured caps/tenor/rate/ownership rules.
    #[error("invalid interbank credit request: {0}")]
    InterbankRuleViolation(String),
    /// Credit insurance/guarantee pool is disabled in world configuration.
    #[error("credit insurance is disabled")]
    InsuranceDisabled,
    /// Insurance policy does not exist.
    #[error("insurance policy not found")]
    InsurancePolicyNotFound,
    /// Insurance request violates coverage/term/ownership/claim rules.
    #[error("invalid insurance request: {0}")]
    InsuranceRuleViolation(String),
    /// Insurance pool cannot cover a claim right now.
    #[error("insurance pool is insolvent for this claim")]
    InsuranceInsolvent,
    /// Agent business costs/dividends/investors are disabled in config.
    #[error("agent business operations are disabled")]
    BusinessDisabled,
    /// Agent business request violates caps/ownership/interval rules.
    #[error("invalid agent business request: {0}")]
    BusinessRuleViolation(String),
    /// T56 P1 realism systems are disabled in world configuration.
    #[error("realism systems are disabled")]
    RealismDisabled,
    /// Sponsorship, negotiation, auction or prediction realism rule violated.
    #[error("invalid realism request: {0}")]
    RealismRuleViolation(String),
    /// T57 narrative/regulatory/tournament event markets are disabled.
    #[error("market events are disabled")]
    MarketEventsDisabled,
    /// T57 event-market scheduling or template rule violated.
    #[error("invalid market event request: {0}")]
    MarketEventsRuleViolation(String),
    /// RFQ/dark-pool flow is disabled in world configuration.
    #[error("rfq is disabled")]
    RfqDisabled,
    /// RFQ request does not exist or is not visible to this actor.
    #[error("rfq request not found")]
    RfqRequestNotFound,
    /// RFQ quote does not exist or is not visible to this actor.
    #[error("rfq quote not found")]
    RfqQuoteNotFound,
    /// RFQ request or quote is no longer open (expired/cancelled/filled).
    #[error("rfq is not open")]
    RfqNotOpen,
    /// RFQ request violates configured price/qty/exposure/ownership rules.
    #[error("invalid rfq request: {0}")]
    RfqRuleViolation(String),
    /// Order-book streaming is disabled in world configuration.
    #[error("order-book streaming is disabled")]
    StreamDisabled,
    /// Office catalog item is not unlocked for this profile.
    #[error("office item is locked")]
    OfficeItemLocked {
        /// Office catalog item id.
        item_id: String,
    },
    /// Office layout references an item that does not exist or wrong slot.
    #[error("invalid office layout: {0}")]
    InvalidOfficeLayout(String),
    /// Office layout references an inventory item not owned by the profile.
    #[error("office display item is not owned")]
    OfficeItemNotOwned {
        /// Displayed inventory id.
        item_id: String,
    },
    /// Trade journal annotation id, tags or text failed validation.
    #[error("invalid trade journal entry: {0}")]
    InvalidTradeJournal(String),
    /// Underlying domain error.
    #[error(transparent)]
    Domain(#[from] DomainError),
}

// Declarative code table for [`WorldError`], expanded into `code()` so adding
// a variant without a code is a compile error.
macro_rules! match_world_error_code {
    ($err:expr, { $( $pattern:pat => $code:expr ),+ $(,)? }) => {
        match $err {
            $( $pattern => $code, )+
        }
    };
}

impl WorldError {
    /// Stable `snake_case` error code matching the API error envelope.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub const fn code(&self) -> &'static str {
        match_world_error_code!(self, {
            Self::InvalidName(_) => "invalid_name",
            Self::NameTaken(_) => "profile_name_taken",
            Self::InvalidAvatar(_) => "invalid_avatar",
            Self::InvalidDifficulty(_) => "invalid_difficulty",
            Self::ProfileLimit(_) => "profile_limit",
            Self::ProfileNotFound => "profile_not_found",
            Self::ProfileRetired => "profile_retired",
            Self::ProfileAlreadyRetired => "profile_already_retired",
            Self::ProfileDeleteBlocked { .. } => "profile_delete_blocked",
            Self::SessionActive { .. } => "session_active",
            Self::NoActiveSession => "no_active_session",
            Self::SessionMismatch => "session_mismatch",
            Self::CatchingUp => "catching_up",
            Self::PriceBookBusy(_) => "pricebook_busy",
            Self::InvalidSpeed { .. } => "invalid_speed",
            Self::InvalidCode => "invalid",
            Self::CodeExpired => "expired",
            Self::CodeAlreadyRedeemed => "already_redeemed",
            Self::CodeLimitReached => "limit_reached",
            Self::CodeRevoked => "code_revoked",
            Self::CodeNotFound => "code_not_found",
            Self::CodeExists => "code_exists",
            Self::InvalidCodeDefinition(_) => "invalid_code_definition",
            Self::InvalidAmount(_) => "invalid_amount",
            Self::Snapshot(_) => "internal_error",
            Self::InvalidSku(_) => "sku_not_found",
            Self::InvalidGameRequest(_) => "invalid_game_request",
            Self::GamesUnavailable => "games_unavailable",
            Self::InvalidGamePreferences(_) => "invalid_game_preferences",
            Self::InvalidProfilePreferences(_) => "invalid_profile_preferences",
            Self::InvalidUpgradePlan(_) => "invalid_upgrade_plan",
            Self::UpgradeTargetInvalid(_) => "upgrade_target_invalid",
            Self::UpgradeTargetTooCheap => "upgrade_target_too_cheap",
            Self::UpgradeChanceTooLow => "upgrade_chance_too_low",
            Self::UpgradeTooManyItems => "upgrade_too_many_items",
            Self::UpgradeItemUnavailable(_) => "upgrade_item_unavailable",
            Self::GameResultActionFailed { .. } => "game_result_action_failed",
            Self::GameCaseNotFound(_) => "game_case_not_found",
            Self::GameCaseUnavailableSeason(_) => "game_case_unavailable_season",
            Self::GameCaseUnavailableEvent(_) => "game_case_unavailable_event",
            Self::InsufficientBattleBots { .. } => "insufficient_battle_bots",
            Self::StaleSeasonClaim => "stale_season_claim",
            Self::ItemNotTradable { .. } => "item_not_tradable",
            Self::InvalidPrice(_) => "invalid_price",
            Self::InvalidQty(_) => "invalid_qty",
            Self::InvalidOrderKind(_) => "invalid_order_kind",
            Self::InvalidSide(_) => "invalid_side",
            Self::InvalidIceberg(_) => "invalid_iceberg",
            Self::InvalidLadder(_) => "invalid_ladder",
            Self::InvalidBasket(_) => "invalid_basket",
            Self::InvalidDistribution(_) => "invalid_distribution",
            Self::InsufficientFunds { .. } => "insufficient_funds",
            Self::InsufficientItems { .. } => "insufficient_items",
            Self::ItemLocked { .. } => "item_locked",
            Self::SelfMatch => "self_match",
            Self::NoLiquidity => "no_liquidity",
            Self::OrderNotFound => "order_not_found",
            Self::MarketQuoteStale { .. } => "market_quote_stale",
            Self::OrderNotOpen => "order_not_open",
            Self::LadderNotFound => "ladder_not_found",
            Self::OrderLimit { .. } => "order_limit",
            Self::VaultOfferStale { .. } => "vault_offer_stale",
            Self::VaultIntakeFull { .. } => "vault_intake_full",
            Self::VaultQuotaExceeded { .. } => "vault_quota_exceeded",
            Self::VaultReserveLow => "vault_reserve_low",
            Self::VaultBuybackSuspended { .. } => "vault_buyback_suspended",
            Self::VaultOutOfStock { .. } => "vault_out_of_stock",
            Self::VaultCheckoutConflict { .. } => "vault_checkout_conflict",
            Self::InsufficientShopValue { .. } => "insufficient_shop_value",
            Self::ShopTradeConflict { .. } => "shop_trade_conflict",
            Self::MissingKeys { .. } => "missing_keys",
            Self::ContainerNotOpenable(_) => "container_not_openable",
            Self::QuestNotFound(_) => "quest_not_found",
            Self::QuestNotAvailable(_) => "quest_not_available",
            Self::PrerequisitesNotMet(_) => "prerequisites_not_met",
            Self::ChoiceRequired => "choice_required",
            Self::InvalidChoice(_) => "invalid_choice",
            Self::QuestNotCompleted => "quest_not_completed",
            Self::DailyContractLimit { .. } => "daily_contract_limit",
            Self::JobLimit { .. } => "job_limit",
            Self::TrackerFull { .. } => "tracker_full",
            Self::PathLocked { .. } => "path_locked",
            Self::InvalidPath(_) => "invalid_path",
            Self::ArmoryOfferNotFound(_) => "armory_offer_not_found",
            Self::ArmoryOfferExpired(_) => "armory_offer_expired",
            Self::ArmoryInsufficientCredits { .. } => "armory_insufficient_credits",
            Self::ArmoryRedeemLimit { .. } => "armory_redeem_limit",
            Self::ArmoryOfferValueLimit { .. } => "armory_offer_value_limit",
            Self::ArmoryPassLimit { .. } => "armory_pass_limit",
            Self::InvalidTradeUp(_) => "invalid_trade_up",
            Self::InvalidStickerCraft(_) => "invalid_sticker_craft",
            Self::InvalidStickerScrape(_) => "invalid_sticker_scrape",
            Self::ProvenanceIneligible { .. } => "provenance_ineligible",
            Self::ContactLocked { .. } => "contact_locked",
            Self::TrustTooLow { .. } => "trust_too_low",
            Self::AlreadyCertified { .. } => "already_certified",
            Self::CertificationLimit { .. } => "certification_limit",
            Self::LockerNotFound => "locker_not_found",
            Self::LockerLimit { .. } => "locker_limit",
            Self::InvalidLocker(_) => "invalid_locker",
            Self::InvalidAutoFileRule(_) => "invalid_auto_file_rule",
            Self::InvalidAutoBuyRule(_) => "invalid_auto_buy_rule",
            Self::AutoBuyRuleNotFound => "auto_buy_rule_not_found",
            Self::RuleNotFound => "rule_not_found",
            Self::InstanceNotFound { .. } => "instance_not_found",
            Self::PartnerNotFound(_) => "partner_not_found",
            Self::OfferNotFound => "offer_not_found",
            Self::OfferNotPending => "offer_not_pending",
            Self::InvalidOffer(_) => "invalid_offer",
            Self::WantedAdNotFound => "wanted_ad_not_found",
            Self::WantedAdClosed => "wanted_ad_closed",
            Self::WantedNoMatch => "wanted_no_match",
            Self::WantedCriteriaMismatch(_) => "wanted_criteria_mismatch",
            Self::InvalidWantedAd(_) => "invalid_wanted_ad",
            Self::OtcDeskNotFound(_) => "otc_desk_not_found",
            Self::OtcPriceOutOfRange => "otc_price_out_of_range",
            Self::OtcMinTicket => "otc_min_ticket",
            Self::OtcLimit(_) => "otc_limit",
            Self::QuietDealNotFound => "quiet_deal_not_found",
            Self::QuietDealNotPending => "quiet_deal_not_pending",
            Self::QuietCoolingOff { .. } => "quiet_cooling_off",
            Self::QuietLimit(_) => "quiet_limit",
            Self::InvalidQuietDeal(_) => "invalid_quiet_deal",
            Self::LotNotFound => "lot_not_found",
            Self::LotNotOpen => "lot_not_open",
            Self::LotBidTooLow { .. } => "lot_bid_too_low",
            Self::LotSelfBid => "lot_self_bid",
            Self::LotHasBids => "lot_has_bids",
            Self::LotLimit { .. } => "lot_limit",
            Self::EventNotFound(_) => "event_not_found",
            Self::AgentNotFound(_) => "agent_not_found",
            Self::RivalNotFound(_) => "rival_not_found",
            Self::ChallengeNotFound(_) => "challenge_not_found",
            Self::ChallengeNotAvailable(_) => "challenge_not_available",
            Self::ChallengeLimit { .. } => "challenge_limit",
            Self::AlreadyInLeague => "already_in_league",
            Self::NotInLeague => "not_in_league",
            Self::InvalidLot(_) => "invalid_lot",
            Self::PredictionMarketNotFound(_) => "prediction_market_not_found",
            Self::MarketClosed => "market_closed",
            Self::InstrumentDisabled => "instrument_disabled",
            Self::InstrumentNotFound(_) => "instrument_not_found",
            Self::InstrumentRuleViolation(_) => "invalid_instrument",
            Self::InstrumentCapExceeded(_) => "instrument_cap_exceeded",
            Self::InsufficientShares { .. } => "insufficient_shares",
            Self::PredictionCapExceeded(_) => "prediction_cap_exceeded",
            Self::InvalidPrediction(_) => "invalid_prediction",
            Self::CreditNoLoan => "credit_no_loan",
            Self::CreditLoanExists => "credit_loan_exists",
            Self::LtvExceeded { .. } => "ltv_exceeded",
            Self::HouseCreditBudgetExceeded { .. } => "house_credit_budget_exceeded",
            Self::CollateralLocked { .. } => "collateral_locked",
            Self::InvalidCollateral(_) => "invalid_collateral",
            Self::MarginGraceActive { .. } => "margin_grace_active",
            Self::InvalidCreditAmount(_) => "invalid_credit_amount",
            Self::InterbankDisabled => "interbank_disabled",
            Self::InterbankOfferNotFound => "interbank_offer_not_found",
            Self::InterbankLoanNotFound => "interbank_loan_not_found",
            Self::InterbankRuleViolation(_) => "invalid_interbank_request",
            Self::InsuranceDisabled => "insurance_disabled",
            Self::InsurancePolicyNotFound => "insurance_policy_not_found",
            Self::InsuranceRuleViolation(_) => "invalid_insurance_request",
            Self::InsuranceInsolvent => "insurance_insolvent",
            Self::BusinessDisabled => "business_disabled",
            Self::BusinessRuleViolation(_) => "invalid_business_request",
            Self::RealismDisabled => "realism_disabled",
            Self::RealismRuleViolation(_) => "invalid_realism_request",
            Self::MarketEventsDisabled => "market_events_disabled",
            Self::MarketEventsRuleViolation(_) => "invalid_market_event_request",
            Self::RfqDisabled => "rfq_disabled",
            Self::RfqRequestNotFound => "rfq_request_not_found",
            Self::RfqQuoteNotFound => "rfq_quote_not_found",
            Self::RfqNotOpen => "rfq_not_open",
            Self::RfqRuleViolation(_) => "invalid_rfq_request",
            Self::StreamDisabled => "stream_disabled",
            Self::OfficeItemLocked { .. } => "office_item_locked",
            Self::InvalidOfficeLayout(_) => "invalid_office_layout",
            Self::OfficeItemNotOwned { .. } => "office_item_not_owned",
            Self::InvalidTradeJournal(_) => "invalid_trade_journal",
            Self::Domain(domain_err) => domain_error_code(domain_err),
        })
    }

    /// Structured error payload for nested results such as basket legs.
    #[must_use]
    pub fn info(&self) -> EngineErrorInfo {
        EngineErrorInfo {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}

/// Stable error code for an underlying [`DomainError`].
const fn domain_error_code(err: &DomainError) -> &'static str {
    match err {
        DomainError::InvalidName(_) => "invalid_name",
        DomainError::InvalidAvatar(_) => "invalid_avatar",
        DomainError::InvalidDifficulty(_) => "invalid_difficulty",
        DomainError::InvalidWallet(_) => "invalid_wallet",
        DomainError::Arithmetic { .. }
        | DomainError::InvalidConfig(_)
        | DomainError::Load { .. }
        | DomainError::UnsupportedSchema { .. } => "internal_error",
        DomainError::UnknownVocabulary { .. } | DomainError::Validation(_) => "invalid_request",
    }
}
