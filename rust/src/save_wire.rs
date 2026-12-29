//! Explicit v1 persistent wire layout. Tags and field order must not be changed in place.
use super::{Error, Reader, Result, Wire, Writer};
use crate::{
    checkpoint, components, contracts, entity, holds, ledger, materials, origin, property,
    simulation, time, timeline, units, world,
};
impl Wire for ledger::CurrencyId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for ledger::AccountId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for materials::ResourceId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for materials::ContainerId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for materials::LotId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for materials::SourceId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for materials::RecipeId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for holds::ReservationId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for property::ItemId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for contracts::AgreementId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for contracts::ObligationId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self(u64::get(r)?))
    }
}
impl Wire for entity::EntityId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.raw().put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Self::from_raw(u64::get(r)?).ok_or(Error::Invalid)
    }
}
impl Wire for time::Instant {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.seconds().put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self::new(u64::get(r)?))
    }
}
impl Wire for time::Span {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.seconds().put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self::new(u64::get(r)?))
    }
}
impl Wire for units::Money {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.raw().put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self::new(u64::get(r)?))
    }
}
impl Wire for entity::Kind {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Province => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Settlement => {
                2u8.put(w)?;
                Ok(())
            }
            Self::Character => {
                3u8.put(w)?;
                Ok(())
            }
            Self::Household => {
                4u8.put(w)?;
                Ok(())
            }
            Self::Cohort => {
                5u8.put(w)?;
                Ok(())
            }
            Self::Polity => {
                6u8.put(w)?;
                Ok(())
            }
            Self::Organization => {
                7u8.put(w)?;
                Ok(())
            }
            Self::Enterprise => {
                8u8.put(w)?;
                Ok(())
            }
            Self::Army => {
                9u8.put(w)?;
                Ok(())
            }
            Self::Item => {
                10u8.put(w)?;
                Ok(())
            }
            Self::Creature => {
                11u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Province),
            2 => Ok(Self::Settlement),
            3 => Ok(Self::Character),
            4 => Ok(Self::Household),
            5 => Ok(Self::Cohort),
            6 => Ok(Self::Polity),
            7 => Ok(Self::Organization),
            8 => Ok(Self::Enterprise),
            9 => Ok(Self::Army),
            10 => Ok(Self::Item),
            11 => Ok(Self::Creature),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for entity::Retirement {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.at.put(w)?;
        self.reason.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            at: Wire::get(r)?,
            reason: Wire::get(r)?,
        })
    }
}
impl Wire for origin::LegacyOrigin {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.source.put(w)?;
        self.schema.put(w)?;
        self.kind.put(w)?;
        self.legacy_id.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            source: Wire::get(r)?,
            schema: Wire::get(r)?,
            kind: Wire::get(r)?,
            legacy_id: Wire::get(r)?,
        })
    }
}
impl Wire for components::ComponentId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Presence => {
                1u8.put(w)?;
                Ok(())
            }
            Self::LegacyOrigin => {
                2u8.put(w)?;
                Ok(())
            }
            Self::Vitality => {
                3u8.put(w)?;
                Ok(())
            }
            Self::Durability => {
                4u8.put(w)?;
                Ok(())
            }
            Self::Classification => {
                5u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Presence),
            2 => Ok(Self::LegacyOrigin),
            3 => Ok(Self::Vitality),
            4 => Ok(Self::Durability),
            5 => Ok(Self::Classification),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for components::Vitality {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.current.put(w)?;
        self.maximum.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            current: Wire::get(r)?,
            maximum: Wire::get(r)?,
        })
    }
}
impl Wire for components::Durability {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.basis_points.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            basis_points: Wire::get(r)?,
        })
    }
}
impl Wire for components::Classification {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.definition.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            definition: Wire::get(r)?,
        })
    }
}
impl Wire for components::Value {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Presence(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::LegacyOrigin(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Vitality(x0) => {
                3u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Durability(x0) => {
                4u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Classification(x0) => {
                5u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Presence(Wire::get(r)?)),
            2 => Ok(Self::LegacyOrigin(Wire::get(r)?)),
            3 => Ok(Self::Vitality(Wire::get(r)?)),
            4 => Ok(Self::Durability(Wire::get(r)?)),
            5 => Ok(Self::Classification(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for components::Change {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Set(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Remove(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Set(Wire::get(r)?)),
            2 => Ok(Self::Remove(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for components::Mutation {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.entity.put(w)?;
        self.change.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            entity: Wire::get(r)?,
            change: Wire::get(r)?,
        })
    }
}
impl Wire for world::Presence {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Anchor => {
                1u8.put(w)?;
                Ok(())
            }
            Self::At(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Unknown => {
                3u8.put(w)?;
                Ok(())
            }
            Self::NonSpatial => {
                4u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Anchor),
            2 => Ok(Self::At(Wire::get(r)?)),
            3 => Ok(Self::Unknown),
            4 => Ok(Self::NonSpatial),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for world::Structural {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Demography(change) => {
                if w.version < 9 {
                    return Err(Error::Version);
                }
                4u8.put(w)?;
                change.put(w)
            }
            Self::Spawn {
                key,
                kind,
                name,
                presence,
            } => {
                1u8.put(w)?;
                key.put(w)?;
                kind.put(w)?;
                name.put(w)?;
                presence.put(w)?;
                Ok(())
            }
            Self::Relocate { entity, presence } => {
                2u8.put(w)?;
                entity.put(w)?;
                presence.put(w)?;
                Ok(())
            }
            Self::Retire { entity, reason } => {
                3u8.put(w)?;
                entity.put(w)?;
                reason.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Spawn {
                key: Wire::get(r)?,
                kind: Wire::get(r)?,
                name: Wire::get(r)?,
                presence: Wire::get(r)?,
            }),
            2 => Ok(Self::Relocate {
                entity: Wire::get(r)?,
                presence: Wire::get(r)?,
            }),
            3 => Ok(Self::Retire {
                entity: Wire::get(r)?,
                reason: Wire::get(r)?,
            }),
            4 if r.version >= 9 => Ok(Self::Demography(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for timeline::EventKey {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.source.put(w)?;
        self.serial.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            source: Wire::get(r)?,
            serial: Wire::get(r)?,
        })
    }
}
impl Wire for timeline::EventKind {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::ReserveExpiry => v7_tag(w, 10),
            Self::ProductionComplete => v6_tag(w, 9),
            Self::CargoArrival => s5_tag(w, 8),
            Self::Signal => {
                1u8.put(w)?;
                Ok(())
            }
            Self::JourneyArrival => {
                2u8.put(w)?;
                Ok(())
            }
            Self::BattleRound => {
                3u8.put(w)?;
                Ok(())
            }
            Self::EconomicCycle => {
                4u8.put(w)?;
                Ok(())
            }
            Self::ClimateCycle => {
                5u8.put(w)?;
                Ok(())
            }
            Self::ContractDeadline => {
                6u8.put(w)?;
                Ok(())
            }
            Self::ContractInspect => {
                7u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Signal),
            2 => Ok(Self::JourneyArrival),
            3 => Ok(Self::BattleRound),
            4 => Ok(Self::EconomicCycle),
            5 => Ok(Self::ClimateCycle),
            6 => Ok(Self::ContractDeadline),
            7 => Ok(Self::ContractInspect),
            8 if r.version >= 5 => Ok(Self::CargoArrival),
            9 if r.version >= 6 => Ok(Self::ProductionComplete),
            10 if r.version >= 7 => Ok(Self::ReserveExpiry),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for timeline::Repeat {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.every.put(w)?;
        self.remaining.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            every: Wire::get(r)?,
            remaining: Wire::get(r)?,
        })
    }
}
impl Wire for timeline::EventSpec {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.key.put(w)?;
        self.at.put(w)?;
        self.phase.put(w)?;
        self.kind.put(w)?;
        self.subject.put(w)?;
        self.repeat.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            key: Wire::get(r)?,
            at: Wire::get(r)?,
            phase: Wire::get(r)?,
            kind: Wire::get(r)?,
            subject: Wire::get(r)?,
            repeat: Wire::get(r)?,
        })
    }
}
impl Wire for timeline::Event {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.spec.put(w)?;
        self.occurrence.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            spec: Wire::get(r)?,
            occurrence: Wire::get(r)?,
        })
    }
}
impl Wire for timeline::Edit {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Schedule(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Cancel(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Reschedule { key, at, phase } => {
                3u8.put(w)?;
                key.put(w)?;
                at.put(w)?;
                phase.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Schedule(Wire::get(r)?)),
            2 => Ok(Self::Cancel(Wire::get(r)?)),
            3 => Ok(Self::Reschedule {
                key: Wire::get(r)?,
                at: Wire::get(r)?,
                phase: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for timeline::Disposition {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Continue => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Stop => {
                2u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Continue),
            2 => Ok(Self::Stop),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for ledger::TxId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.source.put(w)?;
        self.serial.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            source: Wire::get(r)?,
            serial: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::Currency {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.code.put(w)?;
        self.decimals.put(w)?;
        self.issuer.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            code: Wire::get(r)?,
            decimals: Wire::get(r)?,
            issuer: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::Account {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.currency.put(w)?;
        self.owner.put(w)?;
        self.controller.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            currency: Wire::get(r)?,
            owner: Wire::get(r)?,
            controller: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::Reason {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Trade => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Wage => {
                2u8.put(w)?;
                Ok(())
            }
            Self::Tax => {
                3u8.put(w)?;
                Ok(())
            }
            Self::Gift => {
                4u8.put(w)?;
                Ok(())
            }
            Self::Exchange => {
                5u8.put(w)?;
                Ok(())
            }
            Self::Issue => {
                6u8.put(w)?;
                Ok(())
            }
            Self::Destroy => {
                7u8.put(w)?;
                Ok(())
            }
            Self::Other => {
                8u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Trade),
            2 => Ok(Self::Wage),
            3 => Ok(Self::Tax),
            4 => Ok(Self::Gift),
            5 => Ok(Self::Exchange),
            6 => Ok(Self::Issue),
            7 => Ok(Self::Destroy),
            8 => Ok(Self::Other),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for ledger::Leg {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Enforced {
                obligation,
                from,
                to,
                amount,
                hold,
            } => {
                v8_tag(w, 13)?;
                obligation.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                hold.put(w)
            }
            Self::HoldUntil {
                account,
                id,
                amount,
                expiry,
            } => {
                v7_tag(w, 9)?;
                account.put(w)?;
                id.put(w)?;
                amount.put(w)?;
                expiry.put(w)
            }
            Self::FundEscrow {
                account,
                id,
                amount,
                expiry,
                terms,
            } => {
                v7_tag(w, 10)?;
                account.put(w)?;
                id.put(w)?;
                amount.put(w)?;
                expiry.put(w)?;
                terms.put(w)
            }
            Self::EscrowPay {
                id,
                from,
                to,
                amount,
                obligation,
            } => {
                v7_tag(w, 11)?;
                id.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                obligation.put(w)
            }
            Self::Expire { id } => {
                v7_tag(w, 12)?;
                id.put(w)
            }
            Self::Currency(c) => {
                v6_tag(w, 8)?;
                c.put(w)
            }
            Self::Account(change) => {
                s5_tag(w, 7)?;
                change.put(w)
            }
            Self::Transfer { from, to, amount } => {
                1u8.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                Ok(())
            }
            Self::Issue { to, amount } => {
                2u8.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                Ok(())
            }
            Self::Destroy { from, amount } => {
                3u8.put(w)?;
                from.put(w)?;
                amount.put(w)?;
                Ok(())
            }
            Self::Hold {
                account,
                id,
                amount,
            } => {
                4u8.put(w)?;
                account.put(w)?;
                id.put(w)?;
                amount.put(w)?;
                Ok(())
            }
            Self::Release { id, amount } => {
                5u8.put(w)?;
                id.put(w)?;
                amount.put(w)?;
                Ok(())
            }
            Self::Claim { id, amount } => {
                6u8.put(w)?;
                id.put(w)?;
                amount.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Transfer {
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            2 => Ok(Self::Issue {
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            3 => Ok(Self::Destroy {
                from: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            4 => Ok(Self::Hold {
                account: Wire::get(r)?,
                id: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            5 => Ok(Self::Release {
                id: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            6 => Ok(Self::Claim {
                id: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            7 if r.version >= 5 => Ok(Self::Account(Wire::get(r)?)),
            8 if r.version >= 6 => Ok(Self::Currency(Box::new(Wire::get(r)?))),
            9 if r.version >= 7 => Ok(Self::HoldUntil {
                account: Wire::get(r)?,
                id: Wire::get(r)?,
                amount: Wire::get(r)?,
                expiry: Wire::get(r)?,
            }),
            10 if r.version >= 7 => Ok(Self::FundEscrow {
                account: Wire::get(r)?,
                id: Wire::get(r)?,
                amount: Wire::get(r)?,
                expiry: Wire::get(r)?,
                terms: Wire::get(r)?,
            }),
            11 if r.version >= 7 => Ok(Self::EscrowPay {
                id: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
                obligation: Wire::get(r)?,
            }),
            12 if r.version >= 7 => Ok(Self::Expire { id: Wire::get(r)? }),
            13 if r.version >= 8 => Ok(Self::Enforced {
                obligation: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
                hold: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for ledger::Transaction {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.reason.put(w)?;
        self.memo.put(w)?;
        self.actor.put(w)?;
        self.legs.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            reason: Wire::get(r)?,
            memo: Wire::get(r)?,
            actor: Wire::get(r)?,
            legs: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::Authorized {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.tx.put(w)?;
        self.approvers.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            tx: Wire::get(r)?,
            approvers: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::Endpoint {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Account(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Circulation(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Account(Wire::get(r)?)),
            2 => Ok(Self::Circulation(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for ledger::Side {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Debit => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Credit => {
                2u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Debit),
            2 => Ok(Self::Credit),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for ledger::Posting {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.currency.put(w)?;
        self.endpoint.put(w)?;
        self.side.put(w)?;
        self.amount.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            currency: Wire::get(r)?,
            endpoint: Wire::get(r)?,
            side: Wire::get(r)?,
            amount: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::JournalTransaction {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.authorization.put(w)?;
        self.postings.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            authorization: Wire::get(r)?,
            postings: Wire::get(r)?,
        })
    }
}
impl Wire for ledger::JournalBatch {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.at.put(w)?;
        self.joint.put(w)?;
        self.contract.put(w)?;
        self.entries.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            at: Wire::get(r)?,
            joint: Wire::get(r)?,
            contract: Wire::get(r)?,
            entries: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Unit {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Count => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Mass => {
                2u8.put(w)?;
                Ok(())
            }
            Self::Volume => {
                3u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Count),
            2 => Ok(Self::Mass),
            3 => Ok(Self::Volume),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for materials::Resource {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.key.put(w)?;
        self.unit.put(w)?;
        self.quantum.put(w)?;
        self.mass_g.put(w)?;
        self.volume_ml.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            key: Wire::get(r)?,
            unit: Wire::get(r)?,
            quantum: Wire::get(r)?,
            mass_g: Wire::get(r)?,
            volume_ml: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Container {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.place.put(w)?;
        self.controller.put(w)?;
        self.max_mass_g.put(w)?;
        self.max_volume_ml.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            place: Wire::get(r)?,
            controller: Wire::get(r)?,
            max_mass_g: Wire::get(r)?,
            max_volume_ml: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Source {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.resource.put(w)?;
        self.place.put(w)?;
        self.controller.put(w)?;
        self.initial.put(w)?;
        self.quality.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            resource: Wire::get(r)?,
            place: Wire::get(r)?,
            controller: Wire::get(r)?,
            initial: Wire::get(r)?,
            quality: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Quantity {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.resource.put(w)?;
        self.units.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            resource: Wire::get(r)?,
            units: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Recipe {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.key.put(w)?;
        self.inputs.put(w)?;
        self.outputs.put(w)?;
        self.loss_mass_g.put(w)?;
        self.quality_ceiling.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            key: Wire::get(r)?,
            inputs: Wire::get(r)?,
            outputs: Wire::get(r)?,
            loss_mass_g: Wire::get(r)?,
            quality_ceiling: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Origin {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Extracted {
                source,
                transaction,
            } => {
                1u8.put(w)?;
                source.put(w)?;
                transaction.put(w)?;
                Ok(())
            }
            Self::Crafted {
                recipe,
                transaction,
            } => {
                2u8.put(w)?;
                recipe.put(w)?;
                transaction.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Extracted {
                source: Wire::get(r)?,
                transaction: Wire::get(r)?,
            }),
            2 => Ok(Self::Crafted {
                recipe: Wire::get(r)?,
                transaction: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for materials::Lot {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.resource.put(w)?;
        self.container.put(w)?;
        self.units.put(w)?;
        self.quality.put(w)?;
        self.born_at.put(w)?;
        self.created_at.put(w)?;
        self.origin.put(w)?;
        self.parent.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            resource: Wire::get(r)?,
            container: Wire::get(r)?,
            units: Wire::get(r)?,
            quality: Wire::get(r)?,
            born_at: Wire::get(r)?,
            created_at: Wire::get(r)?,
            origin: Wire::get(r)?,
            parent: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Draw {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.lot.put(w)?;
        self.units.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            lot: Wire::get(r)?,
            units: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Loss {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Consumed => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Decay => {
                2u8.put(w)?;
                Ok(())
            }
            Self::Destroyed => {
                3u8.put(w)?;
                Ok(())
            }
            Self::Spilled => {
                4u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Consumed),
            2 => Ok(Self::Decay),
            3 => Ok(Self::Destroyed),
            4 => Ok(Self::Spilled),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for materials::BrokenHold {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.units.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            units: Wire::get(r)?,
        })
    }
}
impl Wire for materials::Operation {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::HoldUntil {
                lot,
                id,
                units,
                expiry,
            } => {
                v7_tag(w, 24)?;
                lot.put(w)?;
                id.put(w)?;
                units.put(w)?;
                expiry.put(w)
            }
            Self::ExpireHold { id } => {
                v7_tag(w, 25)?;
                id.put(w)
            }
            Self::RegisterResource(r) => {
                v6_tag(w, 16)?;
                r.put(w)
            }
            Self::RegisterSource(s) => {
                v6_tag(w, 17)?;
                s.put(w)
            }
            Self::RegisterRecipe(r) => {
                v6_tag(w, 18)?;
                r.put(w)
            }
            Self::Replenish { source, units } => {
                v6_tag(w, 19)?;
                source.put(w)?;
                units.put(w)
            }
            Self::TransitLoss {
                cargo,
                units,
                reason,
            } => {
                v6_tag(w, 20)?;
                cargo.put(w)?;
                units.put(w)?;
                reason.put(w)
            }
            Self::BeginProduction(o) => {
                v6_tag(w, 21)?;
                o.put(w)
            }
            Self::DelayTransit { cargo, arrival } => {
                v6_tag(w, 23)?;
                cargo.put(w)?;
                arrival.put(w)
            }
            Self::FinishProduction { order } => {
                v6_tag(w, 22)?;
                order.put(w)
            }
            Self::Warehouse(change) => {
                s5_tag(w, 13)?;
                change.put(w)
            }
            Self::Dispatch(d) => {
                s5_tag(w, 14)?;
                d.put(w)
            }
            Self::Arrive { cargo } => {
                s5_tag(w, 15)?;
                cargo.put(w)
            }
            Self::Extract {
                source,
                to,
                new_lot,
                units,
            } => {
                1u8.put(w)?;
                source.put(w)?;
                to.put(w)?;
                new_lot.put(w)?;
                units.put(w)?;
                Ok(())
            }
            Self::Move {
                from,
                to,
                new_lot,
                units,
            } => {
                2u8.put(w)?;
                from.put(w)?;
                to.put(w)?;
                new_lot.put(w)?;
                units.put(w)?;
                Ok(())
            }
            Self::Consume {
                from,
                units,
                reason,
            } => {
                3u8.put(w)?;
                from.put(w)?;
                units.put(w)?;
                reason.put(w)?;
                Ok(())
            }
            Self::Hold { lot, id, units } => {
                4u8.put(w)?;
                lot.put(w)?;
                id.put(w)?;
                units.put(w)?;
                Ok(())
            }
            Self::Release { id, units } => {
                5u8.put(w)?;
                id.put(w)?;
                units.put(w)?;
                Ok(())
            }
            Self::Claim { id, units } => {
                6u8.put(w)?;
                id.put(w)?;
                units.put(w)?;
                Ok(())
            }
            Self::Individualize {
                from,
                new_lot,
                item,
                label,
                owner,
                maker,
            } => {
                7u8.put(w)?;
                from.put(w)?;
                new_lot.put(w)?;
                item.put(w)?;
                label.put(w)?;
                owner.put(w)?;
                maker.put(w)?;
                Ok(())
            }
            Self::MoveItem {
                item,
                to,
                new_lot,
                new_owner,
            } => {
                8u8.put(w)?;
                item.put(w)?;
                to.put(w)?;
                new_lot.put(w)?;
                new_owner.put(w)?;
                Ok(())
            }
            Self::DestroyItem { item, reason } => {
                9u8.put(w)?;
                item.put(w)?;
                reason.put(w)?;
                Ok(())
            }
            Self::ForcedLoss {
                from,
                units,
                reason,
                broken,
            } => {
                10u8.put(w)?;
                from.put(w)?;
                units.put(w)?;
                reason.put(w)?;
                broken.put(w)?;
                Ok(())
            }
            Self::Property(x0) => {
                11u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Produce {
                recipe,
                at,
                runs,
                inputs,
                outputs,
            } => {
                12u8.put(w)?;
                recipe.put(w)?;
                at.put(w)?;
                runs.put(w)?;
                inputs.put(w)?;
                outputs.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Extract {
                source: Wire::get(r)?,
                to: Wire::get(r)?,
                new_lot: Wire::get(r)?,
                units: Wire::get(r)?,
            }),
            2 => Ok(Self::Move {
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                new_lot: Wire::get(r)?,
                units: Wire::get(r)?,
            }),
            3 => Ok(Self::Consume {
                from: Wire::get(r)?,
                units: Wire::get(r)?,
                reason: Wire::get(r)?,
            }),
            4 => Ok(Self::Hold {
                lot: Wire::get(r)?,
                id: Wire::get(r)?,
                units: Wire::get(r)?,
            }),
            5 => Ok(Self::Release {
                id: Wire::get(r)?,
                units: Wire::get(r)?,
            }),
            6 => Ok(Self::Claim {
                id: Wire::get(r)?,
                units: Wire::get(r)?,
            }),
            7 => Ok(Self::Individualize {
                from: Wire::get(r)?,
                new_lot: Wire::get(r)?,
                item: Wire::get(r)?,
                label: Wire::get(r)?,
                owner: Wire::get(r)?,
                maker: Wire::get(r)?,
            }),
            8 => Ok(Self::MoveItem {
                item: Wire::get(r)?,
                to: Wire::get(r)?,
                new_lot: Wire::get(r)?,
                new_owner: Wire::get(r)?,
            }),
            9 => Ok(Self::DestroyItem {
                item: Wire::get(r)?,
                reason: Wire::get(r)?,
            }),
            10 => Ok(Self::ForcedLoss {
                from: Wire::get(r)?,
                units: Wire::get(r)?,
                reason: Wire::get(r)?,
                broken: Wire::get(r)?,
            }),
            11 => Ok(Self::Property(Wire::get(r)?)),
            12 => Ok(Self::Produce {
                recipe: Wire::get(r)?,
                at: Wire::get(r)?,
                runs: Wire::get(r)?,
                inputs: Wire::get(r)?,
                outputs: Wire::get(r)?,
            }),
            13 if r.version >= 5 => Ok(Self::Warehouse(Wire::get(r)?)),
            14 if r.version >= 5 => Ok(Self::Dispatch(Wire::get(r)?)),
            15 if r.version >= 5 => Ok(Self::Arrive {
                cargo: Wire::get(r)?,
            }),
            16 if r.version >= 6 => Ok(Self::RegisterResource(Wire::get(r)?)),
            17 if r.version >= 6 => Ok(Self::RegisterSource(Wire::get(r)?)),
            18 if r.version >= 6 => Ok(Self::RegisterRecipe(Box::new(Wire::get(r)?))),
            19 if r.version >= 6 => Ok(Self::Replenish {
                source: Wire::get(r)?,
                units: Wire::get(r)?,
            }),
            20 if r.version >= 6 => Ok(Self::TransitLoss {
                cargo: Wire::get(r)?,
                units: Wire::get(r)?,
                reason: Wire::get(r)?,
            }),
            21 if r.version >= 6 => Ok(Self::BeginProduction(Box::new(Wire::get(r)?))),
            22 if r.version >= 6 => Ok(Self::FinishProduction {
                order: Wire::get(r)?,
            }),
            23 if r.version >= 6 => Ok(Self::DelayTransit {
                cargo: Wire::get(r)?,
                arrival: Wire::get(r)?,
            }),
            24 if r.version >= 7 => Ok(Self::HoldUntil {
                lot: Wire::get(r)?,
                id: Wire::get(r)?,
                units: Wire::get(r)?,
                expiry: Wire::get(r)?,
            }),
            25 if r.version >= 7 => Ok(Self::ExpireHold { id: Wire::get(r)? }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for materials::Transaction {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.actor.put(w)?;
        self.memo.put(w)?;
        self.operations.put(w)?;
        self.approvers.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            actor: Wire::get(r)?,
            memo: Wire::get(r)?,
            operations: Wire::get(r)?,
            approvers: Wire::get(r)?,
        })
    }
}
impl Wire for materials::JournalBatch {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.at.put(w)?;
        self.joint.put(w)?;
        self.contract.put(w)?;
        self.transactions.put(w)?;
        self.draws.put(w)?;
        self.extraction.put(w)?;
        self.created.put(w)?;
        self.loss_mass_g.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            at: Wire::get(r)?,
            joint: Wire::get(r)?,
            contract: Wire::get(r)?,
            transactions: Wire::get(r)?,
            draws: Wire::get(r)?,
            extraction: Wire::get(r)?,
            created: Wire::get(r)?,
            loss_mass_g: Wire::get(r)?,
        })
    }
}
impl Wire for property::AssetId {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Item(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Registered(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Item(Wire::get(r)?)),
            2 => Ok(Self::Registered(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for property::AssetKind {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Item => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Land => {
                2u8.put(w)?;
                Ok(())
            }
            Self::Building => {
                3u8.put(w)?;
                Ok(())
            }
            Self::Enterprise => {
                4u8.put(w)?;
                Ok(())
            }
            Self::Other => {
                5u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Item),
            2 => Ok(Self::Land),
            3 => Ok(Self::Building),
            4 => Ok(Self::Enterprise),
            5 => Ok(Self::Other),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for property::Action {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::SetShares {
                asset,
                representative,
                shares,
            } => {
                v8_tag(w, 10)?;
                asset.put(w)?;
                representative.put(w)?;
                shares.put(w)
            }
            Self::NominateHeir { asset, owner, heir } => {
                v8_tag(w, 11)?;
                asset.put(w)?;
                owner.put(w)?;
                heir.put(w)
            }
            Self::InheritShare {
                asset,
                former,
                heir,
            } => {
                v8_tag(w, 12)?;
                asset.put(w)?;
                former.put(w)?;
                heir.put(w)
            }
            Self::Register {
                entity,
                kind,
                label,
                owner,
                holder,
            } => {
                1u8.put(w)?;
                entity.put(w)?;
                kind.put(w)?;
                label.put(w)?;
                owner.put(w)?;
                holder.put(w)?;
                Ok(())
            }
            Self::Transfer { asset, to } => {
                2u8.put(w)?;
                asset.put(w)?;
                to.put(w)?;
                Ok(())
            }
            Self::ChangeHolder { asset, to } => {
                3u8.put(w)?;
                asset.put(w)?;
                to.put(w)?;
                Ok(())
            }
            Self::GrantUse { asset, user } => {
                4u8.put(w)?;
                asset.put(w)?;
                user.put(w)?;
                Ok(())
            }
            Self::RevokeUse { asset } => {
                5u8.put(w)?;
                asset.put(w)?;
                Ok(())
            }
            Self::PlaceLien { asset, creditor } => {
                6u8.put(w)?;
                asset.put(w)?;
                creditor.put(w)?;
                Ok(())
            }
            Self::ReleaseLien { asset } => {
                7u8.put(w)?;
                asset.put(w)?;
                Ok(())
            }
            Self::Wear { item, amount } => {
                8u8.put(w)?;
                item.put(w)?;
                amount.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Register {
                entity: Wire::get(r)?,
                kind: Wire::get(r)?,
                label: Wire::get(r)?,
                owner: Wire::get(r)?,
                holder: Wire::get(r)?,
            }),
            2 => Ok(Self::Transfer {
                asset: Wire::get(r)?,
                to: Wire::get(r)?,
            }),
            3 => Ok(Self::ChangeHolder {
                asset: Wire::get(r)?,
                to: Wire::get(r)?,
            }),
            4 => Ok(Self::GrantUse {
                asset: Wire::get(r)?,
                user: Wire::get(r)?,
            }),
            5 => Ok(Self::RevokeUse {
                asset: Wire::get(r)?,
            }),
            6 => Ok(Self::PlaceLien {
                asset: Wire::get(r)?,
                creditor: Wire::get(r)?,
            }),
            7 => Ok(Self::ReleaseLien {
                asset: Wire::get(r)?,
            }),
            8 => Ok(Self::Wear {
                item: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            10 if r.version >= 8 => Ok(Self::SetShares {
                asset: Wire::get(r)?,
                representative: Wire::get(r)?,
                shares: Wire::get(r)?,
            }),
            11 if r.version >= 8 => Ok(Self::NominateHeir {
                asset: Wire::get(r)?,
                owner: Wire::get(r)?,
                heir: Wire::get(r)?,
            }),
            12 if r.version >= 8 => Ok(Self::InheritShare {
                asset: Wire::get(r)?,
                former: Wire::get(r)?,
                heir: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for contracts::Terms {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Money(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Goods {
                resource,
                min_quality,
            } => {
                2u8.put(w)?;
                resource.put(w)?;
                min_quality.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Money(Wire::get(r)?)),
            2 => Ok(Self::Goods {
                resource: Wire::get(r)?,
                min_quality: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for contracts::Agreement {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.a.put(w)?;
        self.b.put(w)?;
        self.label.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            a: Wire::get(r)?,
            b: Wire::get(r)?,
            label: Wire::get(r)?,
        })
    }
}
impl Wire for contracts::Promise {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.debtor.put(w)?;
        self.creditor.put(w)?;
        self.terms.put(w)?;
        self.amount.put(w)?;
        self.due.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            debtor: Wire::get(r)?,
            creditor: Wire::get(r)?,
            terms: Wire::get(r)?,
            amount: Wire::get(r)?,
            due: Wire::get(r)?,
        })
    }
}
impl Wire for contracts::Security {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::MoneyHold(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::GoodsHold(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Lien(x0) => {
                3u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::MoneyHold(Wire::get(r)?)),
            2 => Ok(Self::GoodsHold(Wire::get(r)?)),
            3 => Ok(Self::Lien(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for contracts::Action {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::NominateHeir {
                obligation,
                side,
                heir,
            } => {
                v8_tag(w, 13)?;
                obligation.put(w)?;
                side.put(w)?;
                heir.put(w)
            }
            Self::ReplaceParty {
                obligation,
                side,
                former,
                next,
            } => {
                v8_tag(w, 14)?;
                obligation.put(w)?;
                side.put(w)?;
                former.put(w)?;
                next.put(w)
            }
            Self::InheritParty {
                obligation,
                side,
                former,
                heir,
            } => {
                v8_tag(w, 15)?;
                obligation.put(w)?;
                side.put(w)?;
                former.put(w)?;
                heir.put(w)
            }
            Self::Guarantee {
                obligation,
                guarantor,
                limit,
            } => {
                v8_tag(w, 16)?;
                obligation.put(w)?;
                guarantor.put(w)?;
                limit.put(w)
            }
            Self::ReleaseGuarantee { obligation } => {
                v8_tag(w, 17)?;
                obligation.put(w)
            }
            Self::PayGuarantee {
                obligation,
                from,
                to,
                amount,
            } => {
                v8_tag(w, 18)?;
                obligation.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)
            }
            Self::AuthorizeEnforcement {
                obligation,
                officer,
                rank,
                limit,
            } => {
                v8_tag(w, 19)?;
                obligation.put(w)?;
                officer.put(w)?;
                rank.put(w)?;
                limit.put(w)
            }
            Self::RevokeEnforcement { obligation } => {
                v8_tag(w, 20)?;
                obligation.put(w)
            }
            Self::Enforce {
                obligation,
                from,
                to,
                amount,
                hold,
            } => {
                v8_tag(w, 21)?;
                obligation.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                hold.put(w)
            }
            Self::PayEscrow {
                obligation,
                from,
                to,
                amount,
                hold,
            } => {
                v7_tag(w, 12)?;
                obligation.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                hold.put(w)
            }
            Self::Open {
                agreement,
                promises,
            } => {
                1u8.put(w)?;
                agreement.put(w)?;
                promises.put(w)?;
                Ok(())
            }
            Self::OpenLoan {
                agreement,
                promise,
                from,
                to,
                principal,
            } => {
                2u8.put(w)?;
                agreement.put(w)?;
                promise.put(w)?;
                from.put(w)?;
                to.put(w)?;
                principal.put(w)?;
                Ok(())
            }
            Self::Pay {
                obligation,
                from,
                to,
                amount,
                hold,
            } => {
                3u8.put(w)?;
                obligation.put(w)?;
                from.put(w)?;
                to.put(w)?;
                amount.put(w)?;
                hold.put(w)?;
                Ok(())
            }
            Self::Deliver {
                obligation,
                from,
                to,
                new_lot,
                units,
                hold,
            } => {
                4u8.put(w)?;
                obligation.put(w)?;
                from.put(w)?;
                to.put(w)?;
                new_lot.put(w)?;
                units.put(w)?;
                hold.put(w)?;
                Ok(())
            }
            Self::ObserveDeadline { obligation } => {
                5u8.put(w)?;
                obligation.put(w)?;
                Ok(())
            }
            Self::Reschedule { obligation, due } => {
                6u8.put(w)?;
                obligation.put(w)?;
                due.put(w)?;
                Ok(())
            }
            Self::Waive { obligation, amount } => {
                7u8.put(w)?;
                obligation.put(w)?;
                amount.put(w)?;
                Ok(())
            }
            Self::SetUncollectible { obligation, value } => {
                8u8.put(w)?;
                obligation.put(w)?;
                value.put(w)?;
                Ok(())
            }
            Self::Attach { obligation, key } => {
                9u8.put(w)?;
                obligation.put(w)?;
                key.put(w)?;
                Ok(())
            }
            Self::Inspect { obligation } => {
                10u8.put(w)?;
                obligation.put(w)?;
                Ok(())
            }
            Self::Detach { obligation } => {
                11u8.put(w)?;
                obligation.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Open {
                agreement: Wire::get(r)?,
                promises: Wire::get(r)?,
            }),
            2 => Ok(Self::OpenLoan {
                agreement: Wire::get(r)?,
                promise: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                principal: Wire::get(r)?,
            }),
            3 => Ok(Self::Pay {
                obligation: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
                hold: Wire::get(r)?,
            }),
            4 => Ok(Self::Deliver {
                obligation: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                new_lot: Wire::get(r)?,
                units: Wire::get(r)?,
                hold: Wire::get(r)?,
            }),
            5 => Ok(Self::ObserveDeadline {
                obligation: Wire::get(r)?,
            }),
            6 => Ok(Self::Reschedule {
                obligation: Wire::get(r)?,
                due: Wire::get(r)?,
            }),
            7 => Ok(Self::Waive {
                obligation: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            8 => Ok(Self::SetUncollectible {
                obligation: Wire::get(r)?,
                value: Wire::get(r)?,
            }),
            9 => Ok(Self::Attach {
                obligation: Wire::get(r)?,
                key: Wire::get(r)?,
            }),
            10 => Ok(Self::Inspect {
                obligation: Wire::get(r)?,
            }),
            11 => Ok(Self::Detach {
                obligation: Wire::get(r)?,
            }),
            12 if r.version >= 7 => Ok(Self::PayEscrow {
                obligation: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
                hold: Wire::get(r)?,
            }),
            13 if r.version >= 8 => Ok(Self::NominateHeir {
                obligation: Wire::get(r)?,
                side: Wire::get(r)?,
                heir: Wire::get(r)?,
            }),
            14 if r.version >= 8 => Ok(Self::ReplaceParty {
                obligation: Wire::get(r)?,
                side: Wire::get(r)?,
                former: Wire::get(r)?,
                next: Wire::get(r)?,
            }),
            15 if r.version >= 8 => Ok(Self::InheritParty {
                obligation: Wire::get(r)?,
                side: Wire::get(r)?,
                former: Wire::get(r)?,
                heir: Wire::get(r)?,
            }),
            16 if r.version >= 8 => Ok(Self::Guarantee {
                obligation: Wire::get(r)?,
                guarantor: Wire::get(r)?,
                limit: Wire::get(r)?,
            }),
            17 if r.version >= 8 => Ok(Self::ReleaseGuarantee {
                obligation: Wire::get(r)?,
            }),
            18 if r.version >= 8 => Ok(Self::PayGuarantee {
                obligation: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
            }),
            19 if r.version >= 8 => Ok(Self::AuthorizeEnforcement {
                obligation: Wire::get(r)?,
                officer: Wire::get(r)?,
                rank: Wire::get(r)?,
                limit: Wire::get(r)?,
            }),
            20 if r.version >= 8 => Ok(Self::RevokeEnforcement {
                obligation: Wire::get(r)?,
            }),
            21 if r.version >= 8 => Ok(Self::Enforce {
                obligation: Wire::get(r)?,
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                amount: Wire::get(r)?,
                hold: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for contracts::Command {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.actor.put(w)?;
        self.memo.put(w)?;
        self.approvers.put(w)?;
        self.action.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            actor: Wire::get(r)?,
            memo: Wire::get(r)?,
            approvers: Wire::get(r)?,
            action: Wire::get(r)?,
        })
    }
}
impl Wire for contracts::Evidence {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Money(x0) => {
                1u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Goods(x0) => {
                2u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Money(Wire::get(r)?)),
            2 => Ok(Self::Goods(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for contracts::Entry {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.at.put(w)?;
        self.command.put(w)?;
        self.evidence.put(w)?;
        self.observed.put(w)?;
        self.money_basis_revision.put(w)?;
        self.goods_basis_revision.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            at: Wire::get(r)?,
            command: Wire::get(r)?,
            evidence: Wire::get(r)?,
            observed: Wire::get(r)?,
            money_basis_revision: Wire::get(r)?,
            goods_basis_revision: Wire::get(r)?,
        })
    }
}
impl Wire for simulation::Revisions {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.world.put(w)?;
        self.agenda.put(w)?;
        self.money.put(w)?;
        self.goods.put(w)?;
        self.contracts.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            world: Wire::get(r)?,
            agenda: Wire::get(r)?,
            money: Wire::get(r)?,
            goods: Wire::get(r)?,
            contracts: Wire::get(r)?,
        })
    }
}
impl Wire for simulation::Cause {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Event { event, disposition } => {
                1u8.put(w)?;
                event.put(w)?;
                disposition.put(w)?;
                Ok(())
            }
            Self::Idle => {
                2u8.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Event {
                event: Wire::get(r)?,
                disposition: Wire::get(r)?,
            }),
            2 => Ok(Self::Idle),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for simulation::Watch {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Reserve { target, due } => {
                v7_tag(w, 5)?;
                target.put(w)?;
                due.put(w)
            }
            Self::Production { order, finish } => {
                v6_tag(w, 4)?;
                order.put(w)?;
                finish.put(w)
            }
            Self::Cargo { lot, arrival } => {
                s5_tag(w, 3)?;
                lot.put(w)?;
                arrival.put(w)
            }
            Self::Deadline { obligation, due } => {
                1u8.put(w)?;
                obligation.put(w)?;
                due.put(w)?;
                Ok(())
            }
            Self::Inspect { obligation } => {
                2u8.put(w)?;
                obligation.put(w)?;
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Deadline {
                obligation: Wire::get(r)?,
                due: Wire::get(r)?,
            }),
            2 => Ok(Self::Inspect {
                obligation: Wire::get(r)?,
            }),
            3 if r.version >= 5 => Ok(Self::Cargo {
                lot: Wire::get(r)?,
                arrival: Wire::get(r)?,
            }),
            4 if r.version >= 6 => Ok(Self::Production {
                order: Wire::get(r)?,
                finish: Wire::get(r)?,
            }),
            5 if r.version >= 7 => Ok(Self::Reserve {
                target: Wire::get(r)?,
                due: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for simulation::Economy {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::None => {
                1u8.put(w)?;
                Ok(())
            }
            Self::Direct { money, goods } => {
                2u8.put(w)?;
                money.put(w)?;
                goods.put(w)?;
                Ok(())
            }
            Self::Contract(x0) => {
                3u8.put(w)?;
                x0.put(w)?;
                Ok(())
            }
            Self::Independent(batch) => {
                4u8.put(w)?;
                w.count(batch.operations().len(), crate::composite::MAX_OPERATIONS)?;
                for (id, action) in batch.operations() {
                    id.0.put(w)?;
                    match action {
                        simulation::EconomicAction::Money(tx) => {
                            1u8.put(w)?;
                            tx.put(w)?;
                        }
                        simulation::EconomicAction::Goods(tx) => {
                            2u8.put(w)?;
                            tx.put(w)?;
                        }
                        simulation::EconomicAction::Contract(tx) => {
                            3u8.put(w)?;
                            tx.put(w)?;
                        }
                        simulation::EconomicAction::Exchange { money, goods } => {
                            4u8.put(w)?;
                            money.put(w)?;
                            goods.put(w)?;
                        }
                        simulation::EconomicAction::SecuredLoan(bundle) => {
                            if w.version < 4 {
                                return Err(Error::Version);
                            }
                            5u8.put(w)?;
                            bundle.loan.put(w)?;
                            bundle.lien.0.put(w)?;
                            bundle.asset.put(w)?;
                            bundle.pledge_id.put(w)?;
                        }
                    }
                }
                Ok(())
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::None),
            2 => Ok(Self::Direct {
                money: Wire::get(r)?,
                goods: Wire::get(r)?,
            }),
            3 => Ok(Self::Contract(Wire::get(r)?)),
            4 => {
                let count = r.count(crate::composite::MAX_OPERATIONS)?;
                let mut actions = Vec::new();
                for _ in 0..count {
                    let id = crate::composite::OpId(u32::get(r)?);
                    let action = match u8::get(r)? {
                        1 => simulation::EconomicAction::Money(Wire::get(r)?),
                        2 => simulation::EconomicAction::Goods(Wire::get(r)?),
                        3 => simulation::EconomicAction::Contract(Wire::get(r)?),
                        4 => simulation::EconomicAction::Exchange {
                            money: Wire::get(r)?,
                            goods: Wire::get(r)?,
                        },
                        5 if r.version >= 4 => {
                            simulation::EconomicAction::SecuredLoan(simulation::SecuredLoan {
                                loan: Wire::get(r)?,
                                lien: crate::composite::OpId(u32::get(r)?),
                                asset: Wire::get(r)?,
                                pledge_id: Wire::get(r)?,
                            })
                        }
                        _ => return Err(Error::Invalid),
                    };
                    actions.push((id, action));
                }
                Ok(Self::Independent(simulation::IndependentEconomy(actions)))
            }
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for simulation::Receipt {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.at.put(w)?;
        self.id.put(w)?;
        self.cause.put(w)?;
        self.before.put(w)?;
        self.after.put(w)?;
        self.created.put(w)?;
        self.watch.put(w)?;
        self.automatic_action.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            at: Wire::get(r)?,
            id: Wire::get(r)?,
            cause: Wire::get(r)?,
            before: Wire::get(r)?,
            after: Wire::get(r)?,
            created: Wire::get(r)?,
            watch: Wire::get(r)?,
            automatic_action: Wire::get(r)?,
        })
    }
}
impl Wire for simulation::Entry {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.receipt.put(w)?;
        self.actor.put(w)?;
        self.memo.put(w)?;
        self.structural.put(w)?;
        self.mutations.put(w)?;
        self.queue.put(w)?;
        self.added_watches.put(w)?;
        self.removed_watches.put(w)?;
        self.economy.put(w)?;
        if w.version >= 3 {
            w.count(self.watch_links.len(), crate::composite::MAX_OPERATIONS)?;
            for link in &self.watch_links {
                link.producer.0.put(w)?;
                link.watcher.0.put(w)?;
                link.slot.put(w)?;
                link.key.put(w)?;
            }
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        let mut entry = Self {
            receipt: Wire::get(r)?,
            actor: Wire::get(r)?,
            memo: Wire::get(r)?,
            structural: Wire::get(r)?,
            mutations: Wire::get(r)?,
            queue: Wire::get(r)?,
            added_watches: Wire::get(r)?,
            removed_watches: Wire::get(r)?,
            economy: Wire::get(r)?,
            watch_links: Vec::new(),
        };
        if r.version >= 3 {
            let count = r.count(crate::composite::MAX_OPERATIONS)?;
            for _ in 0..count {
                entry.watch_links.push(simulation::WatchLink {
                    producer: crate::composite::OpId(u32::get(r)?),
                    watcher: crate::composite::OpId(u32::get(r)?),
                    slot: u16::get(r)?,
                    key: Wire::get(r)?,
                });
            }
        }
        Ok(entry)
    }
}
impl Wire for checkpoint::EntityRow {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.kind.put(w)?;
        self.name.put(w)?;
        self.created.put(w)?;
        self.retirement.put(w)?;
        self.presence.put(w)?;
        self.origin.put(w)?;
        self.vitality.put(w)?;
        self.durability.put(w)?;
        self.classification.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            kind: Wire::get(r)?,
            name: Wire::get(r)?,
            created: Wire::get(r)?,
            retirement: Wire::get(r)?,
            presence: Wire::get(r)?,
            origin: Wire::get(r)?,
            vitality: Wire::get(r)?,
            durability: Wire::get(r)?,
            classification: Wire::get(r)?,
        })
    }
}
impl Wire for checkpoint::WorldState {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.at.put(w)?;
        self.next.put(w)?;
        self.rows.put(w)?;
        if w.version >= 9 {
            self.population.put(w)?;
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            at: Wire::get(r)?,
            next: Wire::get(r)?,
            rows: Wire::get(r)?,
            population: if r.version >= 9 {
                Wire::get(r)?
            } else {
                Default::default()
            },
        })
    }
}
impl Wire for checkpoint::AgendaState {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.at.put(w)?;
        self.frontier.put(w)?;
        self.count.put(w)?;
        self.limit.put(w)?;
        self.pending.put(w)?;
        self.used.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            at: Wire::get(r)?,
            frontier: Wire::get(r)?,
            count: Wire::get(r)?,
            limit: Wire::get(r)?,
            pending: Wire::get(r)?,
            used: Wire::get(r)?,
        })
    }
}
impl Wire for checkpoint::MoneyState {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.currencies.put(w)?;
        self.accounts.put(w)?;
        self.journal.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            currencies: Wire::get(r)?,
            accounts: Wire::get(r)?,
            journal: Wire::get(r)?,
        })
    }
}
impl Wire for checkpoint::GoodsState {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.revision.put(w)?;
        self.resources.put(w)?;
        self.containers.put(w)?;
        self.sources.put(w)?;
        self.recipes.put(w)?;
        self.journal.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            revision: Wire::get(r)?,
            resources: Wire::get(r)?,
            containers: Wire::get(r)?,
            sources: Wire::get(r)?,
            recipes: Wire::get(r)?,
            journal: Wire::get(r)?,
        })
    }
}
impl Wire for checkpoint::Checkpoint {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.world.put(w)?;
        self.agenda.put(w)?;
        self.money.put(w)?;
        self.goods.put(w)?;
        self.contracts.put(w)?;
        self.revision.put(w)?;
        self.baseline.put(w)?;
        self.baseline_at.put(w)?;
        self.watches.put(w)?;
        self.journal.put(w)?;
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            world: Wire::get(r)?,
            agenda: Wire::get(r)?,
            money: Wire::get(r)?,
            goods: Wire::get(r)?,
            contracts: Wire::get(r)?,
            revision: Wire::get(r)?,
            baseline: Wire::get(r)?,
            baseline_at: Wire::get(r)?,
            watches: Wire::get(r)?,
            journal: Wire::get(r)?,
        })
    }
}

fn s5_tag(w: &mut Writer, tag: u8) -> Result<()> {
    if w.version < 5 {
        return Err(Error::Version);
    }
    tag.put(w)
}

impl Wire for ledger::AccountChange {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Nominate { account, successor } => {
                v6_tag(w, 4)?;
                account.put(w)?;
                successor.put(w)
            }
            Self::Succeed { account, former } => {
                v6_tag(w, 5)?;
                account.put(w)?;
                former.put(w)
            }
            Self::Open(account) => {
                1u8.put(w)?;
                account.put(w)
            }
            Self::Controller { account, next } => {
                2u8.put(w)?;
                account.put(w)?;
                next.put(w)
            }
            Self::Close(account) => {
                3u8.put(w)?;
                account.put(w)
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Open(Wire::get(r)?)),
            2 => Ok(Self::Controller {
                account: Wire::get(r)?,
                next: Wire::get(r)?,
            }),
            3 => Ok(Self::Close(Wire::get(r)?)),
            4 if r.version >= 6 => Ok(Self::Nominate {
                account: Wire::get(r)?,
                successor: Wire::get(r)?,
            }),
            5 if r.version >= 6 => Ok(Self::Succeed {
                account: Wire::get(r)?,
                former: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}

impl Wire for materials::WarehouseChange {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Nominate {
                warehouse,
                successor,
            } => {
                v6_tag(w, 4)?;
                warehouse.put(w)?;
                successor.put(w)
            }
            Self::Relocate { warehouse, place } => {
                v6_tag(w, 6)?;
                warehouse.put(w)?;
                place.put(w)
            }
            Self::Succeed { warehouse, former } => {
                v6_tag(w, 5)?;
                warehouse.put(w)?;
                former.put(w)
            }
            Self::Open(warehouse) => {
                1u8.put(w)?;
                warehouse.put(w)
            }
            Self::Controller { warehouse, next } => {
                2u8.put(w)?;
                warehouse.put(w)?;
                next.put(w)
            }
            Self::Close(warehouse) => {
                3u8.put(w)?;
                warehouse.put(w)
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Open(Wire::get(r)?)),
            2 => Ok(Self::Controller {
                warehouse: Wire::get(r)?,
                next: Wire::get(r)?,
            }),
            3 => Ok(Self::Close(Wire::get(r)?)),
            4 if r.version >= 6 => Ok(Self::Nominate {
                warehouse: Wire::get(r)?,
                successor: Wire::get(r)?,
            }),
            5 if r.version >= 6 => Ok(Self::Succeed {
                warehouse: Wire::get(r)?,
                former: Wire::get(r)?,
            }),
            6 if r.version >= 6 => Ok(Self::Relocate {
                warehouse: Wire::get(r)?,
                place: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}

impl Wire for materials::Dispatch {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.from.put(w)?;
        self.to.put(w)?;
        self.cargo.put(w)?;
        self.units.put(w)?;
        self.arrival.put(w)?;
        self.event.put(w)?;
        self.phase.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            from: Wire::get(r)?,
            to: Wire::get(r)?,
            cargo: Wire::get(r)?,
            units: Wire::get(r)?,
            arrival: Wire::get(r)?,
            event: Wire::get(r)?,
            phase: Wire::get(r)?,
        })
    }
}

fn v6_tag(w: &mut Writer, tag: u8) -> Result<()> {
    if w.version < 6 {
        return Err(Error::Version);
    }
    tag.put(w)
}

impl Wire for materials::ProductionOrder {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.recipe.put(w)?;
        self.site.put(w)?;
        self.worker.put(w)?;
        self.runs.put(w)?;
        self.inputs.put(w)?;
        self.outputs.put(w)?;
        self.finish.put(w)?;
        self.event.put(w)?;
        self.phase.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            recipe: Wire::get(r)?,
            site: Wire::get(r)?,
            worker: Wire::get(r)?,
            runs: Wire::get(r)?,
            inputs: Wire::get(r)?,
            outputs: Wire::get(r)?,
            finish: Wire::get(r)?,
            event: Wire::get(r)?,
            phase: Wire::get(r)?,
        })
    }
}

fn v7_tag(w: &mut Writer, tag: u8) -> Result<()> {
    if w.version < 7 {
        return Err(Error::Version);
    }
    tag.put(w)
}

impl Wire for holds::Expiry {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.at.put(w)?;
        self.event.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            at: Wire::get(r)?,
            event: Wire::get(r)?,
        })
    }
}
impl Wire for holds::Escrow {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.obligation.put(w)?;
        self.beneficiary.put(w)?;
        self.agent.put(w)?;
        self.successor.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            obligation: Wire::get(r)?,
            beneficiary: Wire::get(r)?,
            agent: Wire::get(r)?,
            successor: Wire::get(r)?,
        })
    }
}
impl Wire for simulation::ReserveTarget {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Money(id) => {
                1u8.put(w)?;
                id.put(w)
            }
            Self::Goods(id) => {
                2u8.put(w)?;
                id.put(w)
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Money(Wire::get(r)?)),
            2 => Ok(Self::Goods(Wire::get(r)?)),
            _ => Err(Error::Invalid),
        }
    }
}

fn v8_tag(w: &mut Writer, tag: u8) -> Result<()> {
    if w.version < 8 {
        return Err(Error::Version);
    }
    tag.put(w)
}

impl Wire for contracts::Party {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Debtor => 1u8.put(w),
            Self::Creditor => 2u8.put(w),
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Debtor),
            2 => Ok(Self::Creditor),
            _ => Err(Error::Invalid),
        }
    }
}

use crate::population;

impl Wire for population::CohortKey {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.place.put(w)?;
        self.group.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            place: Wire::get(r)?,
            group: Wire::get(r)?,
        })
    }
}

impl Wire for population::Cohort {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.opening.put(w)?;
        self.anonymous.put(w)?;
        self.named.put(w)?;
        self.born.put(w)?;
        self.died.put(w)?;
        self.arrived.put(w)?;
        self.left.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            opening: Wire::get(r)?,
            anonymous: Wire::get(r)?,
            named: Wire::get(r)?,
            born: Wire::get(r)?,
            died: Wire::get(r)?,
            arrived: Wire::get(r)?,
            left: Wire::get(r)?,
        })
    }
}

impl Wire for population::Population {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.cohorts.put(w)?;
        self.named.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            cohorts: Wire::get(r)?,
            named: Wire::get(r)?,
        })
    }
}

impl Wire for population::Cause {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Household => 1u8.put(w),
            Self::FoodShortage => 2u8.put(w),
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Household),
            2 => Ok(Self::FoodShortage),
            _ => Err(Error::Invalid),
        }
    }
}

impl Wire for population::Change {
    fn put(&self, w: &mut Writer) -> Result<()> {
        match self {
            Self::Birth { cohort, count } => {
                1u8.put(w)?;
                cohort.put(w)?;
                count.put(w)
            }
            Self::Death { cohort, count } => {
                2u8.put(w)?;
                cohort.put(w)?;
                count.put(w)
            }
            Self::Migrate {
                from,
                to,
                count,
                cause,
            } => {
                3u8.put(w)?;
                from.put(w)?;
                to.put(w)?;
                count.put(w)?;
                cause.put(w)
            }
            Self::Name { person, cohort } => {
                4u8.put(w)?;
                person.put(w)?;
                cohort.put(w)
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Birth {
                cohort: Wire::get(r)?,
                count: Wire::get(r)?,
            }),
            2 => Ok(Self::Death {
                cohort: Wire::get(r)?,
                count: Wire::get(r)?,
            }),
            3 => Ok(Self::Migrate {
                from: Wire::get(r)?,
                to: Wire::get(r)?,
                count: Wire::get(r)?,
                cause: Wire::get(r)?,
            }),
            4 => Ok(Self::Name {
                person: Wire::get(r)?,
                cohort: Wire::get(r)?,
            }),
            _ => Err(Error::Invalid),
        }
    }
}
