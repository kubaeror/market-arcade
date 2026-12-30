//! Error mapping from engine/domain errors to the HTTP API contract.
//!
//! Error code strings are the canonical engine codes (`WorldError::code`);
//! this module only declares HTTP statuses and extra envelope fields. The
//! table is exhaustive (no catch-all), so a new `WorldError` variant must be
//! assigned a status here. `crates/server/tests/api_error_codes.rs` checks
//! parity with `docs/API.md` and the engine code table.

use axum::http::StatusCode;
use domain::DomainError;
use engine::WorldError;

use super::ApiError;

const BAD_REQUEST: StatusCode = StatusCode::BAD_REQUEST;
const CONFLICT: StatusCode = StatusCode::CONFLICT;
const FORBIDDEN: StatusCode = StatusCode::FORBIDDEN;
const GONE: StatusCode = StatusCode::GONE;
const NOT_FOUND: StatusCode = StatusCode::NOT_FOUND;
const SERVICE_UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

/// Maps one `WorldError` variant to its status and optional JSON extras.
///
/// `$code` is always `err.code()`; only status and extras live in the table.
macro_rules! world_error_mapping {
    (
        $err:expr, $code:expr, $message:expr;
        $(
            $pattern:pat => $target:ident $( ( $inner:ident ) )?
                $( { $($key:literal : $value:expr),* $(,)? } )? ;
        )+
    ) => {
        match $err {
            $(
                $pattern => world_error_mapping!(
                    @arm $target $( ( $inner ) )?, $code, $message
                    $(, { $($key : $value),* } )?
                ),
            )+
        }
    };
    (@arm INTERNAL, $code:expr, $message:expr) => {
        ApiError::internal(&$message)
    };
    (@arm DELEGATE ( $inner:ident ), $code:expr, $message:expr) => {
        ApiError::from($inner)
    };
    (@arm $status:ident, $code:expr, $message:expr, { $($key:literal : $value:expr),* }) => {{
        let mapped = world_error_mapping!(@arm $status, $code, $message);
        $( let mapped = mapped.with_serialized_extra($key, $value); )*
        mapped
    }};
    (@arm $status:ident, $code:expr, $message:expr) => {
        ApiError::new($status, $code, $message)
    };
}

impl From<WorldError> for ApiError {
    #[allow(clippy::too_many_lines)]
    fn from(err: WorldError) -> Self {
        let code = err.code();
        let message = err.to_string();
        world_error_mapping!(
            err, code, message;
            WorldError::Snapshot(_) => INTERNAL;
            WorldError::Domain(domain_err) => DELEGATE(domain_err);
            WorldError::PriceBookBusy(_) => CONFLICT;

            // 400 Bad Request
            WorldError::InvalidName(_) | WorldError::InvalidAvatar(_)
                | WorldError::InvalidDifficulty(_) | WorldError::InvalidSpeed { .. }
                | WorldError::InvalidCode | WorldError::InvalidCodeDefinition(_)
                | WorldError::InvalidAmount(_) | WorldError::InvalidPrice(_)
                | WorldError::InvalidQty(_) | WorldError::InvalidOrderKind(_)
                | WorldError::InvalidSide(_) | WorldError::InvalidIceberg(_)
                | WorldError::InvalidLadder(_) | WorldError::InvalidBasket(_)
                | WorldError::InvalidDistribution(_) | WorldError::SelfMatch
                | WorldError::NoLiquidity | WorldError::InvalidChoice(_)
                | WorldError::InvalidPath(_) | WorldError::InvalidTradeUp(_)
                | WorldError::InvalidStickerCraft(_) | WorldError::InvalidStickerScrape(_)
                | WorldError::InvalidLocker(_)
                | WorldError::InvalidAutoFileRule(_) | WorldError::InvalidAutoBuyRule(_)
                | WorldError::InvalidOffer(_)
                | WorldError::WantedNoMatch | WorldError::WantedCriteriaMismatch(_)
                | WorldError::InvalidWantedAd(_) | WorldError::OtcPriceOutOfRange
                | WorldError::OtcMinTicket | WorldError::InvalidQuietDeal(_)
                | WorldError::LotSelfBid | WorldError::InvalidLot(_)
                | WorldError::InvalidPrediction(_) | WorldError::InstrumentRuleViolation(_)
                | WorldError::InvalidCollateral(_)
                | WorldError::InvalidCreditAmount(_)
                | WorldError::InterbankRuleViolation(_)
                | WorldError::InsuranceRuleViolation(_)
                | WorldError::BusinessRuleViolation(_)
                | WorldError::RealismRuleViolation(_)
                | WorldError::MarketEventsRuleViolation(_)
                | WorldError::InvalidOfficeLayout(_)
                | WorldError::InvalidTradeJournal(_)
                | WorldError::InvalidGameRequest(_)
                | WorldError::InvalidGamePreferences(_)
                | WorldError::InvalidProfilePreferences(_)
                | WorldError::InvalidUpgradePlan(_)
                | WorldError::UpgradeTargetInvalid(_)
                | WorldError::UpgradeTargetTooCheap
                | WorldError::UpgradeChanceTooLow
                | WorldError::UpgradeTooManyItems
                | WorldError::UpgradeItemUnavailable(_)
                | WorldError::RfqRuleViolation(_) => BAD_REQUEST;
            WorldError::InsufficientFunds { required_cents, available_cents } => BAD_REQUEST { "required_cents": required_cents, "available_cents": available_cents };
            WorldError::GameResultActionFailed { item_id, code: item_code, message: _ } => BAD_REQUEST { "item_id": item_id, "item_code": item_code };
            WorldError::InsufficientItems { sku, requested, available } => BAD_REQUEST { "sku": sku, "requested": requested, "available": available };
            WorldError::ItemLocked { item_id, unlock_at_ms, lock_scope } => BAD_REQUEST { "item_id": item_id, "unlock_at_ms": unlock_at_ms, "lock_scope": lock_scope };
            WorldError::MissingKeys { container_sku, key_sku, required, available } => BAD_REQUEST { "container_sku": container_sku, "key_sku": key_sku, "required": required, "available": available };
            WorldError::ProvenanceIneligible { sku } => BAD_REQUEST { "sku": sku };
            WorldError::LotBidTooLow { minimum_cents } => BAD_REQUEST { "minimum_cents": minimum_cents };
            WorldError::InsufficientShares { requested, available } => BAD_REQUEST { "requested": requested, "available": available };
            WorldError::OfficeItemNotOwned { item_id } => BAD_REQUEST { "item_id": item_id };

            // 404 Not Found
            WorldError::ProfileNotFound | WorldError::CodeNotFound | WorldError::InvalidSku(_)
                | WorldError::OrderNotFound | WorldError::LadderNotFound
                | WorldError::ContainerNotOpenable(_) | WorldError::QuestNotFound(_)
                | WorldError::ArmoryOfferNotFound(_) | WorldError::LockerNotFound
                | WorldError::RuleNotFound | WorldError::AutoBuyRuleNotFound
                | WorldError::OfferNotFound
                | WorldError::WantedAdNotFound | WorldError::QuietDealNotFound
                | WorldError::LotNotFound | WorldError::EventNotFound(_)
                | WorldError::AgentNotFound(_)
                | WorldError::RivalNotFound(_) | WorldError::ChallengeNotFound(_)
                | WorldError::PredictionMarketNotFound(_)
                | WorldError::InstrumentNotFound(_)
                | WorldError::InterbankOfferNotFound
                | WorldError::InterbankLoanNotFound
                | WorldError::InsurancePolicyNotFound
                | WorldError::RfqRequestNotFound
                | WorldError::RfqQuoteNotFound
                | WorldError::StreamDisabled
                | WorldError::GameCaseNotFound(_) => NOT_FOUND;
            WorldError::InstanceNotFound { instance_id } => NOT_FOUND { "instance_id": instance_id };
            WorldError::PartnerNotFound(partner) => NOT_FOUND { "partner": partner };
            WorldError::OtcDeskNotFound(desk) => NOT_FOUND { "desk": desk };

            // 403 Forbidden
            WorldError::PrerequisitesNotMet(_) => FORBIDDEN;
            WorldError::PathLocked { chapter } => FORBIDDEN { "chapter": chapter };
            WorldError::ContactLocked { contact } => FORBIDDEN { "contact": contact };
            WorldError::TrustTooLow { contact, required, current } => FORBIDDEN { "contact": contact, "required": required, "current": current };

            // 409 Conflict
            WorldError::NameTaken(_) | WorldError::ProfileLimit(_) | WorldError::ProfileRetired
                | WorldError::ProfileAlreadyRetired | WorldError::SessionActive { .. }
                | WorldError::NoActiveSession | WorldError::SessionMismatch | WorldError::CatchingUp
                | WorldError::CodeAlreadyRedeemed | WorldError::CodeLimitReached
                | WorldError::CodeExists | WorldError::OrderNotOpen | WorldError::OrderLimit { .. }
                | WorldError::VaultReserveLow | WorldError::QuestNotAvailable(_)
                | WorldError::ChoiceRequired | WorldError::QuestNotCompleted
                | WorldError::OfferNotPending | WorldError::WantedAdClosed | WorldError::OtcLimit(_)
                | WorldError::QuietDealNotPending | WorldError::QuietLimit(_)
                | WorldError::LotNotOpen | WorldError::LotHasBids
                | WorldError::ChallengeNotAvailable(_) | WorldError::AlreadyInLeague
                | WorldError::NotInLeague | WorldError::MarketClosed
                | WorldError::PredictionCapExceeded(_)
                | WorldError::InstrumentDisabled
                | WorldError::InstrumentCapExceeded(_)
                | WorldError::CreditNoLoan
                | WorldError::CreditLoanExists
                | WorldError::GameCaseUnavailableSeason(_)
                | WorldError::GameCaseUnavailableEvent(_)
                | WorldError::InterbankDisabled
                | WorldError::InsuranceDisabled
                | WorldError::InsuranceInsolvent
                | WorldError::BusinessDisabled
                | WorldError::RealismDisabled
                | WorldError::MarketEventsDisabled
                | WorldError::RfqDisabled
                | WorldError::RfqNotOpen
                | WorldError::StaleSeasonClaim => CONFLICT;
            WorldError::InsufficientBattleBots { requested, available } => CONFLICT { "requested": requested, "available": available };
            WorldError::VaultOfferStale { offer_id, reason } => CONFLICT { "offer_id": offer_id, "reason": reason };
            WorldError::VaultIntakeFull { sku } => CONFLICT { "sku": sku };
            WorldError::VaultQuotaExceeded { scope, remaining } => CONFLICT { "scope": scope, "remaining": remaining };
            WorldError::VaultBuybackSuspended { sku } => CONFLICT { "sku": sku };
            WorldError::ItemNotTradable { sku } => CONFLICT { "sku": sku };
            WorldError::VaultOutOfStock { sku, requested, available } => CONFLICT { "sku": sku, "requested": requested, "available": available };
            WorldError::VaultCheckoutConflict { changed_lines, new_total_cents } => CONFLICT { "changed_lines": changed_lines, "new_total_cents": new_total_cents };
            WorldError::InsufficientShopValue { give_value_cents, receive_value_cents } => CONFLICT { "give_value_cents": give_value_cents, "receive_value_cents": receive_value_cents };
            WorldError::ShopTradeConflict { changed_lines, new_total_cents, give_value_cents, required_topup_cents } => CONFLICT { "changed_lines": changed_lines, "new_total_cents": new_total_cents, "give_value_cents": give_value_cents, "required_topup_cents": required_topup_cents };
            WorldError::DailyContractLimit { max } => CONFLICT { "max": max };
            WorldError::JobLimit { max } => CONFLICT { "max": max };
            WorldError::TrackerFull { max } => CONFLICT { "max": max };
            WorldError::ArmoryInsufficientCredits { required, available } => CONFLICT { "required": required, "available": available };
            WorldError::ArmoryRedeemLimit { offer, max } => CONFLICT { "offer": offer, "max": max };
            WorldError::ArmoryOfferValueLimit { offer, fvm_cents, max_fvm_cents } => CONFLICT { "offer": offer, "fvm_cents": fvm_cents, "max_fvm_cents": max_fvm_cents };
            WorldError::ArmoryPassLimit { max } => CONFLICT { "max": max };
            WorldError::AlreadyCertified { instance_id } => CONFLICT { "instance_id": instance_id };
            WorldError::CertificationLimit { max } => CONFLICT { "max": max };
            WorldError::LockerLimit { max } => CONFLICT { "max": max };
            WorldError::QuietCoolingOff { exposure, resume_below } => CONFLICT { "exposure": exposure, "resume_below": resume_below };
            WorldError::LotLimit { max } => CONFLICT { "max": max };
            WorldError::ChallengeLimit { max } => CONFLICT { "max": max };
            WorldError::LtvExceeded { ltv_bps, max_ltv_bps } => CONFLICT { "ltv_bps": ltv_bps, "max_ltv_bps": max_ltv_bps };
            WorldError::HouseCreditBudgetExceeded { requested_cents, available_cents } => CONFLICT { "requested_cents": requested_cents, "available_cents": available_cents };
            WorldError::CollateralLocked { item_id } => CONFLICT { "item_id": item_id };
            WorldError::MarginGraceActive { deadline_ms } => CONFLICT { "deadline_ms": deadline_ms };
            WorldError::OfficeItemLocked { item_id } => CONFLICT { "item_id": item_id };
            WorldError::ProfileDeleteBlocked { blockers } => CONFLICT { "blockers": blockers };
            WorldError::MarketQuoteStale { quote_id, reason } => CONFLICT { "quote_id": quote_id, "reason": reason };

            // 410 Gone
            WorldError::CodeExpired | WorldError::CodeRevoked | WorldError::ArmoryOfferExpired(_) => GONE;

            // 503 Service Unavailable
            WorldError::GamesUnavailable => SERVICE_UNAVAILABLE;

        )
    }
}

impl From<DomainError> for ApiError {
    fn from(err: DomainError) -> Self {
        let message = err.to_string();
        match err {
            DomainError::Arithmetic { .. }
            | DomainError::InvalidConfig(_)
            | DomainError::Load { .. }
            | DomainError::UnsupportedSchema { .. } => Self::internal(&message),
            DomainError::InvalidName(_) => Self::bad_request("invalid_name", message),
            DomainError::InvalidAvatar(_) => Self::bad_request("invalid_avatar", message),
            DomainError::InvalidDifficulty(_) => Self::bad_request("invalid_difficulty", message),
            DomainError::InvalidWallet(_) => Self::bad_request("invalid_wallet", message),
            DomainError::UnknownVocabulary { .. } | DomainError::Validation(_) => {
                Self::bad_request("invalid_request", message)
            }
        }
    }
}
